//! Which files a review covers: the full or incremental diff, minus ignored, empty, oversized
//! and over-limit files, plus the PR manifest.

use std::collections::{HashMap, HashSet};

use adus_core::job::Trigger;
use adus_core::types::normalize_path;
use adus_db::connections::Connection;
use adus_db::ignore::{IgnoreMatcher, default_ignore_paths, effective_ignore_paths};
use adus_db::reviews;
use adus_db::settings::Settings;
use adus_git::diff::{added_line_count, intersect_hunks};
use adus_git::{FileDiff, FileStatus, GitError, GitProvider, PullRequest, RepoRef};
use uuid::Uuid;

use super::Engine;
use crate::error::{EngineError, db_error};
use crate::finding::CommentableRange;
use crate::prompt::{ManifestFile, SkipReason, build_manifest};

/// Satu file yang akan direview, beserta baris dan rentang hunk yang boleh dikomentari.
struct Target {
    file: FileDiff,
    allowed: CommentableRange,
}

pub(super) struct TargetInput<'a> {
    pub(super) conn: &'a Connection,
    pub(super) git: &'a dyn GitProvider,
    pub(super) repo_ref: &'a RepoRef,
    pub(super) repo_id: Uuid,
    pub(super) pr_number: i64,
    pub(super) review_id: Uuid,
    pub(super) pr: &'a PullRequest,
    pub(super) trigger: Trigger,
    pub(super) settings: &'a Settings,
}

pub(super) struct PreparedTargets {
    pub(super) files: Vec<FileDiff>,
    pub(super) allowed: HashMap<String, CommentableRange>,
    pub(super) skipped: Vec<(String, SkipReason)>,
    pub(super) ignored: usize,
    pub(super) manifest: String,
}

pub(super) enum TargetPrep {
    Ready(PreparedTargets),
    Skipped(&'static str),
}

impl Engine {
    /// Fetch incremental or full diff targets, filter ignored/empty/oversized/over-limit files,
    /// and build the PR manifest.
    pub(super) async fn prepare_targets(
        &self,
        input: TargetInput<'_>,
    ) -> Result<TargetPrep, EngineError> {
        let TargetInput {
            conn,
            git,
            repo_ref,
            repo_id,
            pr_number,
            review_id,
            pr,
            trigger,
            settings,
        } = input;

        // Updated + review sebelumnya di commit lain → hanya baris dari commit baru.
        let last = match trigger {
            Trigger::Updated => reviews::last_done(&self.db, repo_id, pr_number)
                .await
                .map_err(db_error)?
                .and_then(|review| review.head_sha),
            _ => None,
        };
        if last.as_deref() == Some(pr.head_sha.as_str()) {
            return Ok(TargetPrep::Skipped("already_reviewed"));
        }
        let full = match git.pr_diff(repo_ref, pr).await {
            Ok(files) => files,
            Err(err) => return Err(self.fetch_error(conn, err).await),
        };
        // The PR file manifest lists every file of the PR, not only those reviewed now.
        let manifest_files: Vec<ManifestFile> = full.iter().map(ManifestFile::from_diff).collect();
        let candidates = match last {
            None => full_targets(full),
            Some(last_head) => match git.diff_between(repo_ref, &last_head, &pr.head_sha).await {
                Ok(changed) => incremental_targets(changed, full),
                // Setelah force-push commit lama bisa hilang; review penuh saja daripada gagal terus.
                Err(GitError::NotFound) => {
                    tracing::warn!(%review_id, "previous head not found, falling back to a full review");
                    full_targets(full)
                }
                Err(err) => return Err(self.fetch_error(conn, err).await),
            },
        };

        let matcher = ignore_matcher(&effective_ignore_paths(settings));
        let max_files = usize::try_from(settings.max_files_per_review).unwrap_or(0);
        let max_lines = usize::try_from(settings.max_patch_lines_per_file).unwrap_or(0);
        let mut allowed: HashMap<String, CommentableRange> = HashMap::new();
        let mut files: Vec<FileDiff> = Vec::new();
        let mut skipped: Vec<(String, SkipReason)> = Vec::new();
        let mut ignored_paths: Vec<String> = Vec::new();
        for target in candidates {
            // File terhapus tidak pernah direview, jadi juga tidak dihitung sebagai di-ignore.
            if target.file.status == FileStatus::Deleted {
                continue;
            }
            // Hanya `path` baru yang dicocokkan, juga untuk file yang di-rename.
            if let Some(matcher) = &matcher
                && matcher.is_ignored(&target.file.path)
            {
                ignored_paths.push(target.file.path);
                continue;
            }
            let Some(patch) = &target.file.patch else {
                skipped.push((target.file.path, SkipReason::NoPatch));
                continue;
            };
            if target.allowed.is_empty() {
                continue; // tidak ada baris baru yang bisa dikomentari
            }
            if added_line_count(patch) > max_lines {
                skipped.push((target.file.path, SkipReason::TooLarge));
            } else if files.len() >= max_files {
                skipped.push((target.file.path, SkipReason::FileLimit));
            } else {
                allowed.insert(normalize_path(&target.file.path), target.allowed);
                files.push(target.file);
            }
        }
        let ignored = ignored_paths.len();

        if files.is_empty() && skipped.is_empty() {
            return Ok(TargetPrep::Skipped("nothing_to_review"));
        }

        let manifest = if files.is_empty() {
            String::new()
        } else {
            let ignored_set: HashSet<&str> = ignored_paths.iter().map(String::as_str).collect();
            let skipped_map: HashMap<&str, SkipReason> = skipped
                .iter()
                .map(|(path, reason)| (path.as_str(), *reason))
                .collect();
            build_manifest(&manifest_files, &ignored_set, &skipped_map)
        };

        Ok(TargetPrep::Ready(PreparedTargets {
            files,
            allowed,
            skipped,
            ignored,
            manifest,
        }))
    }
}

/// Matcher daftar ignore. Daftar tersimpan yang tidak valid tidak boleh menggagalkan review:
/// pakai daftar bawaan, dan bila itu pun gagal, review tanpa ignore (`None`).
fn ignore_matcher(patterns: &[String]) -> Option<IgnoreMatcher> {
    match IgnoreMatcher::new(patterns) {
        Ok(matcher) => return Some(matcher),
        Err(err) => {
            tracing::warn!(error = %err, "stored ignore list is invalid, using the defaults")
        }
    }
    match IgnoreMatcher::new(&default_ignore_paths()) {
        Ok(matcher) => Some(matcher),
        Err(err) => {
            tracing::warn!(error = %err, "default ignore list is invalid, ignoring no files");
            None
        }
    }
}

/// Review penuh: semua baris `+` di patch PR boleh dikomentari.
fn full_targets(full: Vec<FileDiff>) -> Vec<Target> {
    full.into_iter()
        .map(|file| {
            let allowed = CommentableRange::from_patch(file.patch.as_deref().unwrap_or(""));
            Target { file, allowed }
        })
        .collect()
}

/// File dari commit baru yang masih ada di diff PR penuh. Baris yang boleh dikomentari harus
/// baru di commit ini DAN masih berubah di PR (supaya posisinya valid untuk provider).
fn incremental_targets(changed: Vec<FileDiff>, full: Vec<FileDiff>) -> Vec<Target> {
    let full_ranges: HashMap<String, CommentableRange> = full
        .into_iter()
        .map(|file| {
            let range = CommentableRange::from_patch(file.patch.as_deref().unwrap_or(""));
            (file.path, range)
        })
        .collect();
    changed
        .into_iter()
        .filter_map(|file| {
            let in_pr = full_ranges.get(&file.path)?;
            let new_range = CommentableRange::from_patch(file.patch.as_deref().unwrap_or(""));
            let allowed = CommentableRange {
                lines: new_range
                    .lines
                    .intersection(&in_pr.lines)
                    .copied()
                    .collect(),
                hunks: intersect_hunks(&new_range.hunks, &in_pr.hunks),
            };
            Some(Target { file, allowed })
        })
        .collect()
}

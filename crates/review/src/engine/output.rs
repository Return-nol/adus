//! From verified findings to what is posted and recorded: comment bodies with secrets masked,
//! severity counts, and one `review_threads` row per posted finding.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use adus_core::types::{Severity, normalize_path};
use adus_db::review_threads::{self, NewReviewThread};
use adus_git::diff::right_line_end_offset;
use adus_git::{FileDiff, InlineComment, PostedComment};
use uuid::Uuid;

use super::Engine;
use crate::comment::format_inline;
use crate::finding::Suggestion;
use crate::redact::{REDACTED, contains_secret, redact_secrets};
use crate::tools::Toolbox;

/// Last line of a comment whose suggestion was dropped because it held a secret.
const SUGGESTION_OMITTED: &str =
    "_Suggested code omitted: it contained a value that looks like a secret._";

#[derive(Default)]
pub(super) struct ReviewOutput {
    pub(super) counts: BTreeMap<Severity, usize>,
    pub(super) comments: Vec<InlineComment>,
    /// The finding behind each of `comments`, same order.
    pub(super) findings: Vec<Suggestion>,
    /// Tool results that had a secret masked.
    pub(super) redacted_tool_outputs: u64,
    /// Inline comments that had a secret masked or their suggestion dropped.
    pub(super) redacted_comments: usize,
}

pub(super) fn build_review_output(
    files: &[FileDiff],
    mut found: Vec<Suggestion>,
    toolbox: Option<&Toolbox>,
) -> ReviewOutput {
    let patches: HashMap<String, Option<&str>> = files
        .iter()
        .map(|file| (normalize_path(&file.path), file.patch.as_deref()))
        .collect();
    let mut counts: BTreeMap<Severity, usize> = BTreeMap::new();
    let mut redacted_comments = 0;
    let comments = found
        .iter_mut()
        .map(|s| {
            // The one default left: `classify_severity`, or its deadline fallback, has
            // already given every finding a severity; the field stays an `Option` because
            // the Finder sends none. Set here so the recorded thread keeps the posted one.
            let severity = *s.severity.get_or_insert(Severity::Warning);
            *counts.entry(severity).or_default() += 1;
            let end_offset = s.start_line.and_then(|_| {
                let patch = patches.get(s.file.as_str()).copied().flatten()?;
                right_line_end_offset(patch, s.line)
            });
            let (body, redacted) = inline_body(s, severity);
            redacted_comments += usize::from(redacted);
            InlineComment {
                path: s.file.clone(),
                start_line: s.start_line,
                line: s.line,
                end_offset,
                body,
            }
        })
        .collect();
    ReviewOutput {
        counts,
        comments,
        findings: found,
        redacted_tool_outputs: toolbox.map_or(0, Toolbox::redacted_outputs),
        redacted_comments,
    }
}

/// The posted body of one finding with secrets masked. A suggestion that holds a secret, or a
/// value already masked as [`REDACTED`], is dropped (the comment keeps its span, and its body
/// ends with [`SUGGESTION_OMITTED`]), so "Apply suggestion" never writes `[REDACTED]` into
/// code. The flag: something was masked or dropped.
fn inline_body(s: &Suggestion, severity: Severity) -> (String, bool) {
    let leaks = s
        .suggestion
        .as_deref()
        .is_some_and(|code| contains_secret(code) || code.contains(REDACTED));
    let body = if leaks {
        format_inline(
            &Suggestion {
                suggestion: None,
                ..s.clone()
            },
            severity,
        )
    } else {
        format_inline(s, severity)
    };
    let (mut body, masked) = redact_owned(body);
    if leaks {
        body.push_str("\n\n");
        body.push_str(SUGGESTION_OMITTED);
    }
    (body, masked || leaks)
}

/// `text` with secrets masked, and whether anything was.
pub(super) fn redact_owned(text: String) -> (String, bool) {
    if let Cow::Owned(masked) = redact_secrets(&text) {
        return (masked, true);
    }
    (text, false)
}

impl Engine {
    /// One `review_threads` row per posted finding the provider identified. The review is
    /// already posted: a DB error is only logged.
    pub(super) async fn record_threads(
        &self,
        repository_id: Uuid,
        review_id: Uuid,
        pr_number: i64,
        head_sha: &str,
        output: &ReviewOutput,
        posted: &[PostedComment],
    ) {
        // The body is already redacted; the title is stored on its own.
        let titles: Vec<Cow<'_, str>> = output
            .findings
            .iter()
            .map(|f| redact_secrets(&f.title))
            .collect();
        let rows: Vec<NewReviewThread<'_>> = posted
            .iter()
            .filter(|p| !p.comment_id.is_empty())
            .filter_map(|p| {
                let comment = output.comments.get(p.index)?;
                let finding = output.findings.get(p.index)?;
                Some(NewReviewThread {
                    repository_id,
                    review_id: Some(review_id),
                    pr_number,
                    provider_thread_id: p.thread_id.as_deref().unwrap_or(&p.comment_id),
                    root_comment_id: &p.comment_id,
                    path: &comment.path,
                    line: i32::try_from(finding.line).ok(),
                    // `build_review_output` set every finding's severity.
                    severity: finding.severity?,
                    title: titles.get(p.index)?,
                    body: &comment.body,
                    posted_head_sha: head_sha,
                })
            })
            .collect();
        if let Err(err) = review_threads::insert_many(&self.db, &rows).await {
            tracing::warn!(%review_id, error = %err, "could not record finding threads");
        }
    }
}

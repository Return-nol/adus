//! Mesin review: ambil diff PR, jalankan Finder → Verifier → Dedup → Severity → Enrichment,
//! posting temuan, catat di `reviews`. With the clone, the Sharded Rules (`rules_judge.rs`) run
//! next to the Finder and their verified findings join the Verifier's before Dedup.
//!
//! This file keeps the review-row lifecycle, stop requests, the order of a run and its budgets,
//! and posting. `engine/targets.rs` picks the files, `engine/stages.rs` runs the clone and the LLM
//! stages, `engine/output.rs` builds the comments, and `engine/access.rs` holds the connection,
//! model and error helpers every job uses.

mod access;
mod output;
mod stages;
mod targets;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use adus_core::crypto::Cipher;
use adus_core::job::Trigger;
use adus_core::types::ReviewMode;
use adus_db::ignore::title_matches;
use adus_db::repositories::{self, Repository};
use adus_db::reviews::{self, NewReview, ReviewStatus};
use adus_db::{memories, rules, settings};
use adus_git::{GitError, GitProviderFactory, PostedComment};
use adus_llm::router::{ChatService, UsageContext};
use adus_plugins::registry::PluginRegistry;
use sqlx::PgPool;
use tokio::time::Instant;
use uuid::Uuid;

use self::output::{ReviewOutput, redact_owned};
use self::stages::{Deadlines, Stages};
use self::targets::{TargetInput, TargetPrep};
use crate::budget::TokenBudget;
pub use crate::error::EngineError;
use crate::error::{db_error, timed_out};
use crate::prompt::{REPLY_LABEL, adus_body, format_summary};
use crate::small_pr::is_small_pr;
use crate::workspace::RepoCloner;

/// Budget of one Generalist review (`Engine::review_timeout`), small PRs included.
pub const REVIEW_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// Budget of one Specialists review (`Engine::specialists_review_timeout`): three agents per
/// batch at `High` effort need more time than one Generalist agent.
pub const SPECIALISTS_REVIEW_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Hard cap on push validation before the review itself. Its time is not taken from the
/// review's budget (the budget starts after it), so the backstop in `review_pr` and the worker's
/// `JOB_TIMEOUT` both leave room for it.
pub const VALIDATE_TIMEOUT: Duration = Duration::from_secs(120);
/// How often a running review looks for a stop request (`Engine::cancel_poll`).
pub const CANCEL_POLL: Duration = Duration::from_secs(2);

/// Cap of the per-review code index build. It runs beside the review, so it must end well before
/// the review's own budget.
pub const CODEGRAPH_INDEX_TIMEOUT: Duration = adus_plugins::codegraph::CODEGRAPH_INDEX_TIMEOUT;
const _: () = assert!(CODEGRAPH_INDEX_TIMEOUT.as_secs() < REVIEW_TIMEOUT.as_secs());

pub struct Engine {
    pub db: PgPool,
    pub cipher: Arc<Cipher>,
    pub git: Arc<dyn GitProviderFactory>,
    pub chat: Arc<dyn ChatService>,
    /// Shallow-clones the PR head for the agentic tools (`GitCliCloner` in production).
    pub cloner: Arc<dyn RepoCloner>,
    /// Budget of a Generalist review (small PRs and `@adudu review generalist` included): a
    /// review still running when it is used up is stopped and recorded as failed (Fatal).
    /// Production: `REVIEW_TIMEOUT`; tests use short values. The stage deadlines are fractions
    /// of it.
    pub review_timeout: Duration,
    /// Budget of a Specialists review, used like `review_timeout`. Production:
    /// `SPECIALISTS_REVIEW_TIMEOUT`.
    pub specialists_review_timeout: Duration,
    /// Cap of push validation, which runs before the review budget starts. Production:
    /// `VALIDATE_TIMEOUT`.
    pub validate_timeout: Duration,
    /// How often a running review checks for a stop request. Production: `CANCEL_POLL`.
    pub cancel_poll: Duration,
    /// Optional plugins (codegraph); a review reads the admin's switch and the local status.
    pub plugins: PluginRegistry,
}

/// Hasil review yang tidak gagal.
enum Outcome {
    /// On the PR. Its finding threads are recorded once the review deadlines are past.
    Done {
        head_sha: String,
        output: ReviewOutput,
        posted: Vec<PostedComment>,
    },
    /// Alasan snake_case, disimpan di `reviews.skip_reason`.
    Skipped(&'static str),
}

impl Engine {
    /// Review satu PR. Return id baris `reviews`, atau `None` jika repo tidak ada / sudah dihapus
    /// (tidak ada repo untuk dicatat). Selesai, dilewati, dan `Fatal` meninggalkan baris; pada
    /// `Retryable` baris ini dihapus, karena percobaan ulang membuat baris baru (dan worker
    /// mencatat satu baris `failed` jika percobaannya habis).
    pub async fn review_pr(
        &self,
        repository_id: Uuid,
        pr_number: i64,
        trigger: Trigger,
        mode_override: Option<ReviewMode>,
    ) -> Result<Option<Uuid>, EngineError> {
        let Some(repo) = repositories::get(&self.db, repository_id)
            .await
            .map_err(db_error)?
        else {
            return Ok(None);
        };
        let new = NewReview {
            repository_id,
            pr_number,
            trigger,
        };
        let review_id = reviews::insert(&self.db, new).await.map_err(db_error)?.id;

        // Timeout di sini, bukan di worker, supaya baris review tetap dicatat gagal. Fatal:
        // mengulang PR yang sama hanya menghabiskan token LLM lagi sampai timeout lagi.
        // The clone lives inside `run`, so a timeout (or an aborted job) drops and deletes it.
        // `run` cuts itself at its own budget once the mode is known; this is the backstop. The
        // budget starts after push validation, so the backstop adds its cap.
        let backstop =
            self.review_timeout.max(self.specialists_review_timeout) + self.validate_timeout;
        // Set by `run` right before it posts: from then on a stop request is ignored, because
        // the review is already on its way to the PR.
        let posting = AtomicBool::new(false);
        let run = self.run(
            &repo,
            review_id,
            pr_number,
            trigger,
            mode_override,
            &posting,
        );
        // A stop drops `run`, which cleans up the clone and the code index like a timeout does.
        let outcome = tokio::select! {
            outcome = tokio::time::timeout(backstop, run) => match outcome {
                Ok(outcome) => outcome,
                Err(_elapsed) => Err(timed_out()),
            },
            () = self.wait_for_stop(review_id, &posting) => {
                return Ok(self.record_stopped(review_id).await);
            }
        };
        let (status, posted, skip_reason) = match outcome {
            Ok(Outcome::Done {
                head_sha,
                output,
                posted,
            }) => {
                // After every review deadline (still under the job timeout): the review is on
                // the PR, so a slow insert must not turn it into a timed-out failure.
                self.record_threads(
                    repository_id,
                    review_id,
                    pr_number,
                    &head_sha,
                    &output,
                    &posted,
                )
                .await;
                (ReviewStatus::Done, posted.len(), None)
            }
            Ok(Outcome::Skipped(reason)) => (ReviewStatus::Skipped, 0, Some(reason)),
            Err(err) => {
                // A stop wins over any failure (it never retries and never writes `failed`),
                // unless posting began: threads may already be on the PR, so the failure stands.
                if !posting.load(Ordering::Relaxed)
                    && matches!(
                        reviews::cancel_requested(&self.db, review_id).await,
                        Ok(true)
                    )
                {
                    return Ok(self.record_stopped(review_id).await);
                }
                let recorded = match &err {
                    EngineError::Retryable(..) => reviews::delete(&self.db, review_id).await,
                    EngineError::Fatal(message) => {
                        let failed = ReviewStatus::Failed;
                        reviews::finish(&self.db, review_id, failed, 0, Some(message), None).await
                    }
                };
                // Error aslinya yang dikembalikan; gagal mencatat cukup di-log.
                if let Err(db_err) = recorded {
                    tracing::warn!(%review_id, error = %db_err, "could not record review failure");
                }
                return Err(err);
            }
        };
        let posted = i32::try_from(posted).unwrap_or(i32::MAX);
        // Review mungkin sudah terposting: jangan jadikan Retryable (akan posting dua kali).
        let finished = reviews::finish(&self.db, review_id, status, posted, None, skip_reason);
        if let Err(db_err) = finished.await {
            tracing::warn!(%review_id, error = %db_err, "could not record review result");
        }
        Ok(Some(review_id))
    }

    /// Resolves once a stop is requested for `review_id`; stays pending once `posting` is set.
    async fn wait_for_stop(&self, review_id: Uuid, posting: &AtomicBool) {
        let mut tick = tokio::time::interval(self.cancel_poll);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if posting.load(Ordering::Relaxed) {
                return std::future::pending().await;
            }
            match reviews::cancel_requested(&self.db, review_id).await {
                // `run` and this watcher are polled one after the other in the same task, so
                // `posting` cannot change between this check and the drop of `run`: false means
                // nothing was posted yet; true means the stop comes too late.
                Ok(true) if posting.load(Ordering::Relaxed) => {
                    return std::future::pending().await;
                }
                Ok(true) => return,
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(%review_id, error = %err, "could not check for a stop request");
                }
            }
        }
    }

    /// Record a stopped review: nothing was posted, so `finished_at` is the only trace.
    async fn record_stopped(&self, review_id: Uuid) -> Option<Uuid> {
        let finished = reviews::finish(&self.db, review_id, ReviewStatus::Cancelled, 0, None, None);
        if let Err(db_err) = finished.await {
            tracing::warn!(%review_id, error = %db_err, "could not record review stop");
        }
        tracing::info!(%review_id, "review stopped on request");
        Some(review_id)
    }

    async fn run(
        &self,
        repo: &Repository,
        review_id: Uuid,
        pr_number: i64,
        trigger: Trigger,
        mode_override: Option<ReviewMode>,
        posting: &AtomicBool,
    ) -> Result<Outcome, EngineError> {
        // Every budget counts from here, so the fetches and the clone count too.
        let start = Instant::now();
        if !repo.enabled {
            return Ok(Outcome::Skipped("repository_disabled"));
        }
        if trigger != Trigger::Command && !repo.auto_review {
            return Ok(Outcome::Skipped("auto_review_off"));
        }

        let conn = self.connection(repo).await?;
        let (git, repo_ref) = self.provider(&conn, repo)?;

        let pr = match git.get_pr(&repo_ref, pr_number).await {
            Ok(pr) => pr,
            Err(GitError::NotFound) => {
                return Err(EngineError::Fatal("pull request not found".into()));
            }
            Err(err) => return Err(self.fetch_error(&conn, err).await),
        };
        reviews::set_running(&self.db, review_id, &pr.base_sha, &pr.head_sha)
            .await
            .map_err(db_error)?;
        let settings = settings::get(&self.db).await.map_err(db_error)?;
        let is_draft_skip = pr.is_draft && trigger != Trigger::Command;
        let is_title_skip = trigger != Trigger::Command
            && title_matches(&pr.title, &settings.ignored_title_keywords);
        let models = if matches!(trigger, Trigger::Updated | Trigger::Command) {
            match self.models(repo, &settings).await {
                Ok(models) => models,
                Err(err) if is_draft_skip || is_title_skip => {
                    tracing::warn!(
                        %review_id,
                        error = %err,
                        "skipping push validation on skipped PR: could not load models"
                    );
                    None
                }
                Err(err) => return Err(err),
            }
        } else {
            None
        };
        let validation_started = Instant::now();
        let confirmed_fixed = if matches!(trigger, Trigger::Updated | Trigger::Command)
            && let Some((provider_id, _, fast_model)) = &models
        {
            match tokio::time::timeout(
                self.validate_timeout,
                self.validate_open_threads(
                    git.as_ref(),
                    &repo_ref,
                    repo,
                    &pr,
                    (*provider_id, fast_model.as_str()),
                    &settings,
                ),
            )
            .await
            {
                Ok(count) => count,
                Err(_) => {
                    tracing::warn!(%review_id, "push validation timed out");
                    0
                }
            }
        } else {
            0
        };
        let validation_elapsed = validation_started.elapsed();
        let start = start + validation_elapsed;
        if is_draft_skip {
            return Ok(Outcome::Skipped("draft"));
        }

        // Sebelum cek model dan diff: PR yang dilewati tidak memicu komentar atau fetch diff.
        if is_title_skip {
            return Ok(Outcome::Skipped("ignored_title"));
        }
        let models = match trigger {
            Trigger::Updated | Trigger::Command => models,
            Trigger::Opened => self.models(repo, &settings).await?,
        };
        let Some((provider_id, primary_model, fast_model)) = models else {
            // Azure mengirim `updated` juga untuk vote/reviewer: komentar hanya saat PR dibuka
            // atau diminta lewat `@adudu review`, supaya tidak spam.
            // Bukan kegagalan: tanpa baris failed atau dead letter untuk setiap push.
            if trigger == Trigger::Updated {
                return Ok(Outcome::Skipped("no_model"));
            }
            let body = adus_body(
                REPLY_LABEL,
                "Adudu can't review yet: no AI model is configured. \
                 An admin can pick a provider under Settings and its model under AI Providers.",
            );
            // Gagal posting tidak mengubah hasilnya: review tetap tidak bisa jalan.
            match git.post_comment(&repo_ref, pr_number, &body).await {
                Ok(()) => {}
                Err(GitError::Unauthorized) => {
                    self.unauthorized(&conn).await;
                }
                Err(err) => {
                    tracing::warn!(%review_id, error = %err, "could not post no-model comment")
                }
            }
            return Err(EngineError::Fatal("no review model configured".into()));
        };
        let mut mode = mode_override
            .or(repo.review_mode)
            .unwrap_or(settings.review_mode);

        // From here on the run is bounded by the budget it can still end with: a Generalist run
        // stays Generalist, a Specialists run may still be forced to Generalist (small PR). The
        // cut inside, at the effective mode's budget, stays the real one.
        let cut = start
            + match mode {
                ReviewMode::Generalist => self.review_timeout,
                ReviewMode::Specialists => self.specialists_review_timeout.max(self.review_timeout),
            };
        let rest = async {
            let mut targets = match self
                .prepare_targets(TargetInput {
                    conn: &conn,
                    git: git.as_ref(),
                    repo_ref: &repo_ref,
                    repo_id: repo.id,
                    pr_number,
                    review_id,
                    pr: &pr,
                    trigger,
                    settings: &settings,
                })
                .await?
            {
                TargetPrep::Ready(targets) => targets,
                TargetPrep::Skipped(reason) => return Ok(Outcome::Skipped(reason)),
            };

            let (small, rules, memories) = if targets.files.is_empty() {
                (false, Vec::new(), Vec::new())
            } else {
                let rules = rules::applicable(&self.db, repo.id)
                    .await
                    .map_err(db_error)?;
                let memories = memories::applicable(&self.db, repo.id)
                    .await
                    .map_err(db_error)?;
                // A small, low-risk PR is reviewed from the diff alone, in one Generalist pass: no
                // clone and no tools (the same diff-only path as a failed clone, but not a failure).
                // A `Command` (`@adudu review`) always gets the full review.
                let small_pr_max_lines = match trigger {
                    Trigger::Command => 0,
                    _ => u32::try_from(settings.small_pr_max_lines).unwrap_or(0),
                };
                let small = is_small_pr(&targets.files, &rules, small_pr_max_lines);
                if small {
                    mode = ReviewMode::Generalist;
                }
                (small, rules, memories)
            };
            // Read once, for Semantic Dedup. Without it the review still runs, as before.
            let threads = if targets.files.is_empty() {
                Vec::new()
            } else {
                git.list_pr_threads(&repo_ref, pr_number)
                    .await
                    .unwrap_or_else(|err| {
                        tracing::warn!(%review_id, error = %err, "could not list PR threads; deduplicating without them");
                        Vec::new()
                    })
            };

            let budget = self.budget(mode);
            let usage = UsageContext {
                review_id: Some(review_id),
                repository_id: Some(repo.id),
            };
            let stages = Stages {
                conn: &conn,
                git: git.as_ref(),
                repo_ref: &repo_ref,
                pr: &pr,
                mode,
                provider_id,
                primary_model: &primary_model,
                fast_model: &fast_model,
                rules: &rules,
                memories: &memories,
                threads: &threads,
                usage: &usage,
                deadlines: Deadlines::new(start, budget),
                small,
                token_budget: Arc::new(TokenBudget::new(
                    u64::try_from(settings.max_review_input_tokens).unwrap_or(0),
                )),
                requirements_context: settings.requirements_context,
            };
            let mut warnings: Vec<String> = Vec::new();
            let finish = async {
                // Only skipped files left: no clone and no LLM, just the summary.
                let output = if targets.files.is_empty() {
                    ReviewOutput::default()
                } else {
                    self.review_targets(
                        &stages,
                        targets.files,
                        targets.allowed,
                        &targets.manifest,
                        &mut targets.skipped,
                        &mut warnings,
                    )
                    .await?
                };
                let summary = format_summary(
                    &output.counts,
                    &targets.skipped,
                    targets.ignored,
                    &warnings,
                    confirmed_fixed,
                );
                let (summary, summary_redacted) = redact_owned(summary);
                tracing::debug!(
                    redacted_tool_outputs = output.redacted_tool_outputs,
                    redacted_comments = output.redacted_comments + usize::from(summary_redacted),
                    "secret redaction"
                );
                posting.store(true, Ordering::Relaxed);
                match git
                    .post_review(&repo_ref, &pr, &output.comments, &summary)
                    .await
                {
                    Ok(posted) => Ok(Outcome::Done {
                        head_sha: pr.head_sha.clone(),
                        output,
                        posted,
                    }),
                    Err(err) => Err(self.post_error(&conn, err).await),
                }
            };
            match tokio::time::timeout_at(start + budget, finish).await {
                Ok(outcome) => outcome,
                Err(_elapsed) => Err(timed_out()),
            }
        };
        match tokio::time::timeout_at(cut, rest).await {
            Ok(outcome) => outcome,
            Err(_elapsed) => Err(timed_out()),
        }
    }

    /// The time budget of a review in `mode` (the effective mode, after the small-PR force).
    fn budget(&self, mode: ReviewMode) -> Duration {
        match mode {
            ReviewMode::Generalist => self.review_timeout,
            ReviewMode::Specialists => self.specialists_review_timeout,
        }
    }
}

//! The LLM stages of one review: the clone and its fallback, Finder → Verifier with the Sharded
//! Rules beside them, then the post-verify funnel (Dedup → Severity → Enrichment → precedent),
//! each by its deadline.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use adus_core::types::{ReviewMode, normalize_path};
use adus_db::memories::Memory;
use adus_db::plugins;
use adus_db::rules::Rule;
use adus_git::{FileDiff, PrThread};
use adus_llm::ReasoningEffort;
use adus_llm::router::{ChatService, UsageContext};
use adus_plugins::catalog::PluginId;
use futures::future::{self, Either};
use tokio::sync::oneshot;
use tokio::time::Instant;
use uuid::Uuid;

use super::access::PrContext;
use super::output::{ReviewOutput, build_review_output};
use super::targets::PreparedTargets;
use super::{CODEGRAPH_INDEX_TIMEOUT, Engine};
use crate::budget::TokenBudget;
use crate::code_index::CodeIndex;
use crate::dedup::{DedupOutcome, deduplicate_findings};
use crate::discussion::threads_for_dedup;
use crate::enrich::enrich_suggestions;
use crate::error::{EngineError, chat_error};
use crate::finder::{
    FinderFailure, FinderInput, FinderLlm, FinderStats, SynthesisSkipped, collect_candidates,
    count_by_origin, finder_steps_and_refusals, run_finder,
};
use crate::finding::{CandidateFinding, Suggestion};
use crate::llm::LlmContext;
use crate::prompt::{MAX_BATCH_CHARS, ReviewNotes, apply_precedent, batch_targets};
use crate::repo_instructions::load_repo_instructions;
use crate::requirements::{self, LoadInput, Requirements};
use crate::rules_evidence::RuleEvidenceContext;
use crate::rules_judge::{ShardedRulesOutput, run_sharded_rules};
use crate::severity::{classify_severity, fill_unclassified};
use crate::tools::Toolbox;
use crate::verifier::{VerificationReport, VerifyInput, verify_candidates};
use crate::workspace::{RepoWorkspace, WorkspaceError};

/// Summary note when the clone failed (not for auth) and the review saw only the diff.
const CODEBASE_UNAVAILABLE: &str = "Codebase context unavailable — reviewed diff only";

/// Summary note for a small, low-risk PR reviewed without the clone (not a failure).
const SMALL_PR_NOTE: &str = "Small change — reviewed diff only";

/// Summary note when the model rejected tool calling.
const TOOLS_UNSUPPORTED: &str = "Model does not support tool calling — reviewed diff only";

/// Summary note when the fast model rejected the rule evidence collector's tool calling.
const RULES_TOOLS_UNSUPPORTED: &str =
    "Team rules not checked — the fast model does not support tool calling";

/// Both Finder passes, in either review mode, run the primary model at this effort (spec §2).
const FINDER_EFFORT: ReasoningEffort = ReasoningEffort::High;

/// When each stage must be done, as fractions of the run's budget (`review_timeout` or
/// `specialists_review_timeout`) from the run's start (SPEC.md §8.4): Finder (clone included)
/// 55 %, Verifier 80 %, post-verify funnel 93 %; the rest is for posting.
#[derive(Debug, Clone, Copy)]
pub(super) struct Deadlines {
    finder: Instant,
    verifier: Instant,
    post_verify: Instant,
}

impl Deadlines {
    pub(super) fn new(start: Instant, budget: Duration) -> Self {
        let at = |percent: u32| start + budget.saturating_mul(percent) / 100;
        Self {
            finder: at(55),
            verifier: at(80),
            post_verify: at(93),
        }
    }
}

/// Everything the LLM stages of one review share.
pub(super) struct Stages<'a> {
    pub(super) ctx: PrContext<'a>,
    pub(super) mode: ReviewMode,
    pub(super) provider_id: Uuid,
    /// Finder and Verifier model.
    pub(super) primary_model: &'a str,
    /// Fast model (`effective_fast_model()`): Finder Prose Recovery, the Sharded Rules and the
    /// post-verify funnel (Dedup, Severity and Enrichment).
    pub(super) fast_model: &'a str,
    pub(super) rules: &'a [Rule],
    pub(super) memories: &'a [Memory],
    /// The PR's existing discussion (empty when it could not be fetched).
    pub(super) threads: &'a [PrThread],
    pub(super) usage: &'a UsageContext,
    pub(super) deadlines: Deadlines,
    /// A small, low-risk PR: reviewed diff-only in one Generalist pass (`mode` is already
    /// `Generalist`).
    pub(super) small: bool,
    /// Input tokens this run may send (`settings.max_review_input_tokens`), shared by every
    /// Finder, Sharded Rules, Verifier and post-verify call.
    pub(super) token_budget: Arc<TokenBudget>,
    /// `settings.requirements_context`: load the PR's linked requirements for the Verifier.
    pub(super) requirements_context: bool,
}

impl<'a> Stages<'a> {
    fn llm<'b>(&'b self, chat: &'b dyn ChatService, model: &'b str) -> LlmContext<'b> {
        LlmContext {
            chat,
            provider_id: self.provider_id,
            model,
            usage: self.usage,
            token_budget: Some(&self.token_budget),
        }
    }

    fn primary_llm<'b>(&'b self, chat: &'b dyn ChatService) -> LlmContext<'b> {
        self.llm(chat, self.primary_model)
    }

    fn fast_llm<'b>(&'b self, chat: &'b dyn ChatService) -> LlmContext<'b> {
        self.llm(chat, self.fast_model)
    }
}

/// The clone of the PR head, or why there is none.
struct Checkout {
    workspace: Option<Arc<RepoWorkspace>>,
    /// Why the review sees only the diff (`None` with a clone).
    fallback_reason: Option<&'static str>,
    clone_ms: u128,
}

/// What the Finder and the Verifier did.
struct FinderAndVerifier {
    finder: FinderStats,
    /// Findings outside their batch's commentable ranges, or repeated.
    filtered_dropped: usize,
    /// Candidates given to the Verifier.
    queued: usize,
    report: VerificationReport,
}

/// The findings to post, and what the post-verify funnel dropped.
struct FunnelOutput {
    found: Vec<Suggestion>,
    kept_by_origin: String,
    already_raised: usize,
}

/// The counts of the `review stages finished` line.
struct StageStats {
    clone_ms: u128,
    fallback_reason: Option<&'static str>,
    checked: FinderAndVerifier,
    /// Its `findings` were moved on to Dedup.
    rules: ShardedRulesOutput,
    verified_kept: usize,
    dedup_input: usize,
}

impl StageStats {
    fn log(&self, s: &Stages<'_>, funnel: &FunnelOutput) {
        let FinderAndVerifier {
            finder,
            filtered_dropped,
            queued,
            report,
        } = &self.checked;
        let posted = funnel.found.len();
        let budget = s.token_budget.as_ref();
        tracing::info!(
            review_id = s.usage.review_id.map(tracing::field::display),
            review_mode = ?s.mode,
            clone_ms = self.clone_ms,
            fallback_reason = self.fallback_reason,
            finder_tasks = finder.tasks,
            finder_steps = finder.steps,
            gate_refusals = finder.gate_refusals,
            filtered_dropped,
            synthesis_candidates = finder.synthesis_candidates,
            synthesis_skipped = finder.synthesis_skipped,
            rule_shards = self.rules.shards_run,
            rule_candidates = self.rules.candidates,
            rule_verified = self.rules.verified,
            verify_candidates = queued,
            verified_kept = self.verified_kept,
            verifier_kept_unreadable = report.kept_unreadable,
            precedents_cleared = report.precedents_cleared,
            dropped_refuted = report.dropped_refuted,
            dropped_unverified = report.dropped_unverified,
            evidence_gate_runs = report.evidence_gate_runs,
            dedup_dropped = self
                .dedup_input
                .saturating_sub(posted + funnel.already_raised),
            already_raised = funnel.already_raised,
            posted,
            kept_by_origin = %funnel.kept_by_origin,
            budget_used = budget.used(),
            input_tokens = budget.raw_input(),
            cache_read_tokens = budget.cache_read(),
            cache_write_tokens = budget.cache_write(),
            token_budget_reached = budget.exhausted(),
            "review stages finished"
        );
    }
}

impl Engine {
    /// [`Engine::review_stages`] with the requirements stage beside it: the stage starts first
    /// and runs concurrently with the clone and the Finder, bounded by the Finder deadline; the
    /// Verifier waits for its result. A requirement that is late or fails is left out (the
    /// stage never fails the review), and the stage is dropped once the review is done.
    pub(super) async fn review_targets(
        &self,
        s: &Stages<'_>,
        targets: &PreparedTargets,
        notes: &mut ReviewNotes,
    ) -> Result<ReviewOutput, EngineError> {
        let (sender, receiver) = oneshot::channel();
        let changed_paths = targets.files.iter().map(|file| file.path.clone()).collect();
        let load = async {
            let loaded = if s.requirements_context {
                let load = requirements::load(LoadInput {
                    db: &self.db,
                    connection_id: s.ctx.conn.id,
                    git: s.ctx.git,
                    repo: s.ctx.repo_ref,
                    pr: s.ctx.pr,
                    changed_paths,
                    llm: s.fast_llm(self.chat.as_ref()),
                });
                tokio::time::timeout_at(s.deadlines.finder, load)
                    .await
                    .unwrap_or_else(|_elapsed| {
                        tracing::warn!(
                            "requirements not loaded by the finder deadline; verifying without them"
                        );
                        None
                    })
            } else {
                None
            };
            // The review may already be done without the Verifier; then nobody listens.
            let _ = sender.send(loaded.map(Arc::new));
        };
        let review = self.review_stages(s, targets, notes, receiver);
        // `load` first, so its fetch starts before the clone.
        match future::select(std::pin::pin!(load), std::pin::pin!(review)).await {
            Either::Left(((), review)) => review.await,
            Either::Right((output, _load)) => output,
        }
    }

    /// Clone, Finder (with the Sharded Rules next to it when the clone has tools and a rule is
    /// enabled), Verifier and the post-verify funnel for `targets`. Returns the findings to
    /// post; files of a batch no Finder agent reviewed go to `notes.skipped`, and every
    /// degradation adds a note to `notes.warnings`. The Verifier gets the requirements
    /// `requirements` delivers (none when it is closed).
    async fn review_stages(
        &self,
        s: &Stages<'_>,
        targets: &PreparedTargets,
        notes: &mut ReviewNotes,
        requirements: oneshot::Receiver<Option<Arc<Requirements>>>,
    ) -> Result<ReviewOutput, EngineError> {
        let (files, allowed) = (&targets.files, &targets.allowed);
        let Checkout {
            workspace,
            fallback_reason,
            clone_ms,
        } = self.acquire_workspace(s, &mut notes.warnings).await?;
        let repo_instructions = match &workspace {
            Some(workspace) => load_repo_instructions(Arc::clone(workspace)).await,
            None => None,
        };
        let batches = batch_targets(files, s.rules, MAX_BATCH_CHARS);
        // One cache for every agent of this review: the Finder, the Verifier and the rule
        // collectors (the shard calls read their head file past it).
        let toolbox = match workspace {
            Some(workspace) => Some(self.toolbox_for(workspace).await),
            None => None,
        };

        let input = FinderInput {
            pr: s.ctx.pr,
            manifest: &targets.manifest,
            batches: &batches,
            allowed,
            memories: s.memories,
            repo_instructions: repo_instructions.as_deref(),
            mode: s.mode,
        };
        // The Sharded Rules check the team rules only with the repository tools; diff-only,
        // the Finder prompt carries `<rules>` instead.
        let rules_ctx = toolbox
            .as_ref()
            .filter(|_| s.rules.iter().any(|rule| rule.enabled))
            .map(|toolbox| RuleEvidenceContext {
                llm: s.fast_llm(self.chat.as_ref()),
                toolbox,
            });
        let sharded_rules = async {
            match rules_ctx {
                Some(ctx) => {
                    run_sharded_rules(ctx, files, allowed, s.rules, s.deadlines.finder).await
                }
                None => ShardedRulesOutput::default(),
            }
        };
        // The Verifier starts as soon as the Finder is done and checks the Finder's candidates
        // only; the Sharded Rules run beside both by their own deadline, and their verified
        // findings join the Verifier's after both finish.
        let finder_and_verifier =
            self.find_and_verify(s, &input, files, toolbox.as_ref(), notes, requirements);
        let (checked, mut rules) = tokio::join!(finder_and_verifier, sharded_rules);
        let mut checked = checked?;
        settle_rule_findings(
            &mut rules,
            checked.finder.tools_unsupported,
            &mut notes.warnings,
        );
        let mut verified = std::mem::take(&mut checked.report.kept);
        let verified_kept = verified.len();
        verified.append(&mut rules.findings);
        let stats = StageStats {
            clone_ms,
            fallback_reason: if checked.finder.tools_unsupported {
                Some("tools_unsupported")
            } else {
                fallback_reason
            },
            checked,
            rules,
            verified_kept,
            dedup_input: verified.len(),
        };

        let funnel = run_post_verify_funnel(
            s,
            self.chat.as_ref(),
            toolbox.as_ref(),
            targets,
            verified,
            &mut notes.warnings,
        )
        .await;

        // Only when the ceiling changed something (spec decision 15).
        if let Some(warning) = s.token_budget.warning(
            stats.checked.finder.budget_skipped_batches,
            stats.checked.finder.wrap_ups,
            stats.rules.budget_skipped,
        ) {
            notes.warnings.push(warning);
        }
        stats.log(s, &funnel);
        Ok(build_review_output(files, funnel.found, toolbox.as_ref()))
    }

    /// Clone: auth failure is fatal; anything else, or a clone still running at the Finder
    /// deadline (spec decision 12: the clone is part of the Finder budget), falls back to the
    /// diff only.
    async fn acquire_workspace(
        &self,
        s: &Stages<'_>,
        warnings: &mut Vec<String>,
    ) -> Result<Checkout, EngineError> {
        let clone_started = Instant::now();
        let mut fallback_reason = None;
        let clone_spec = if s.small {
            warnings.push(SMALL_PR_NOTE.into());
            fallback_reason = Some("small_pr");
            None
        } else {
            s.ctx.git.clone_spec(s.ctx.repo_ref, s.ctx.pr)
        };
        let workspace = match clone_spec {
            None => None,
            Some(spec) => {
                let clone = self.cloner.clone_pr(&spec);
                match tokio::time::timeout_at(s.deadlines.finder, clone).await {
                    Ok(Ok(workspace)) => Some(Arc::new(workspace)),
                    Ok(Err(WorkspaceError::Unauthorized)) => {
                        return Err(self.unauthorized(s.ctx.conn).await);
                    }
                    Ok(Err(err)) => {
                        tracing::warn!(error = %err, "clone failed; reviewing the diff only");
                        warnings.push(CODEBASE_UNAVAILABLE.into());
                        fallback_reason = Some("clone_failed");
                        None
                    }
                    Err(_elapsed) => {
                        tracing::warn!("clone cut by the finder deadline; reviewing the diff only");
                        warnings.push(CODEBASE_UNAVAILABLE.into());
                        fallback_reason = Some("clone_timed_out");
                        None
                    }
                }
            }
        };
        Ok(Checkout {
            workspace,
            fallback_reason,
            clone_ms: clone_started.elapsed().as_millis(),
        })
    }

    /// The Finder, then the Verifier on its candidates.
    async fn find_and_verify(
        &self,
        s: &Stages<'_>,
        input: &FinderInput<'_>,
        files: &[FileDiff],
        toolbox: Option<&Toolbox>,
        notes: &mut ReviewNotes,
        requirements: oneshot::Receiver<Option<Arc<Requirements>>>,
    ) -> Result<FinderAndVerifier, EngineError> {
        let llm = FinderLlm {
            primary: s.primary_llm(self.chat.as_ref()),
            fast_model: s.fast_model,
            effort: FINDER_EFFORT,
        };
        let finder = run_finder(llm, input, toolbox, s.deadlines.finder).await;
        // Read now: the summary names Finder wrap-ups only, not the Verifier's.
        let finder_wrap_ups = s.token_budget.wrap_ups();
        // From the final tasks, so a re-run without tools does not count a batch twice.
        let budget_skipped_batches = finder
            .tasks
            .iter()
            .filter(|task| matches!(task.result, Err(FinderFailure::TokenBudget)))
            .map(|task| task.batch)
            .collect::<HashSet<_>>()
            .len();
        // Without tool support the Verifier works from the diff as well.
        let verifier_toolbox = if finder.tools_unsupported {
            notes.warnings.push(TOOLS_UNSUPPORTED.into());
            None
        } else {
            toolbox
        };
        let (finder_steps, gate_refusals) = finder_steps_and_refusals(&finder.tasks);
        let stats = FinderStats {
            tools_unsupported: finder.tools_unsupported,
            wrap_ups: finder_wrap_ups,
            budget_skipped_batches,
            tasks: finder.tasks.len(),
            steps: finder_steps,
            gate_refusals,
            synthesis_skipped: finder.synthesis_skipped.map(SynthesisSkipped::label),
            synthesis_candidates: finder.synthesis_candidates,
        };
        let (candidates, filtered_dropped) = collect_candidates(
            finder.tasks,
            input.mode,
            input.batches,
            input.allowed,
            notes,
        )?;
        // Every Finder candidate is queued for the Verifier (no count cap, spec §5).
        let queued = candidates.len();
        let mut report = if candidates.is_empty() {
            VerificationReport::default()
        } else {
            let requirements = requirements.await.ok().flatten();
            // Only the Verifier searches the requirements; the Finder kept the plain tools.
            let requirements_toolbox = requirements
                .as_ref()
                .zip(verifier_toolbox)
                .map(|(req, toolbox)| toolbox.with_requirements(Arc::clone(req)));
            verify_candidates(
                s.primary_llm(self.chat.as_ref()),
                VerifyInput {
                    pr: input.pr,
                    manifest: input.manifest,
                    candidates,
                    targets: files,
                    rules: s.rules,
                    memories: input.memories,
                    repo_instructions: input.repo_instructions,
                    toolbox: verifier_toolbox,
                    requirements: requirements.as_deref(),
                    requirements_toolbox: requirements_toolbox.as_ref(),
                    deadline: s.deadlines.verifier,
                },
            )
            .await
        };
        if let Some(err) = report.all_retryable_error.take() {
            return Err(chat_error(err));
        }
        if report.dropped_unverified > 0 {
            notes.warnings.push(format!(
                "{} candidate finding(s) could not be verified and were omitted",
                report.dropped_unverified
            ));
        }
        Ok(FinderAndVerifier {
            finder: stats,
            filtered_dropped,
            queued,
            report,
        })
    }

    /// The review's toolbox. When the codegraph plugin is switched on and installed on this
    /// process, the code index starts building in the background and the toolbox offers
    /// `find_symbol` and `find_callers`; otherwise only the four read-only tools.
    async fn toolbox_for(&self, workspace: Arc<RepoWorkspace>) -> Toolbox {
        let toolbox = Toolbox::new(Arc::clone(&workspace));
        let enabled = match plugins::is_enabled(&self.db, PluginId::Codegraph.as_str()).await {
            Ok(enabled) => enabled,
            Err(err) => {
                tracing::debug!(error = %err, "could not read the plugin switch; codegraph off");
                false
            }
        };
        match self.plugins.codegraph_for_review(enabled) {
            Some(backend) => toolbox.with_code_index(
                CodeIndex::start(backend, workspace, CODEGRAPH_INDEX_TIMEOUT).await,
            ),
            None => toolbox,
        }
    }
}

/// Decides which side owns the team rules, once the Finder and the Sharded Rules are done.
///
/// A Finder without tool support re-ran diff-only with `<rules>` in its prompt, so it owns the
/// team rules: rule findings would repeat its violations, and Dedup keeps both copies when
/// unsure. Otherwise rules a tool-less fast model could not check stay unchecked.
fn settle_rule_findings(
    rules: &mut ShardedRulesOutput,
    finder_without_tools: bool,
    warnings: &mut Vec<String>,
) {
    if finder_without_tools {
        if !rules.findings.is_empty() {
            tracing::debug!(
                dropped = rules.findings.len(),
                "rule findings dropped: the diff-only Finder re-run checked the team rules"
            );
        }
        rules.findings.clear();
        rules.budget_skipped = 0;
    } else if rules.tools_unsupported {
        warnings.push(RULES_TOOLS_UNSUPPORTED.into());
    }
}

/// Post-verify funnel (spec §6), all by `deadlines.post_verify`: Semantic Dedup, severity,
/// enrichment (which ends with `check_fix`), and precedent application.
async fn run_post_verify_funnel(
    s: &Stages<'_>,
    chat: &dyn ChatService,
    toolbox: Option<&Toolbox>,
    targets: &PreparedTargets,
    verified: Vec<CandidateFinding>,
    warnings: &mut Vec<String>,
) -> FunnelOutput {
    let finding_paths = verified
        .iter()
        .map(|c| normalize_path(&c.suggestion.file))
        .collect();
    let existing = threads_for_dedup(s.threads, &finding_paths);
    let fallback = verified.clone();
    let dedup = deduplicate_findings(s.fast_llm(chat), verified, &existing);
    let DedupOutcome {
        kept,
        already_raised,
    } = match tokio::time::timeout_at(s.deadlines.post_verify, dedup).await {
        Ok(outcome) => outcome,
        Err(_elapsed) => {
            tracing::warn!("semantic dedup cut by the deadline; keeping all findings");
            DedupOutcome {
                kept: fallback,
                already_raised: 0,
            }
        }
    };
    if already_raised > 0 {
        warnings.push(format!(
            "{already_raised} finding(s) skipped: already raised in this PR's discussion."
        ));
    }
    let kept_by_origin = count_by_origin(&kept);
    let mut found: Vec<Suggestion> = kept.into_iter().map(|c| c.suggestion).collect();

    let classify = classify_severity(s.fast_llm(chat), &mut found);
    if tokio::time::timeout_at(s.deadlines.post_verify, classify)
        .await
        .is_err()
    {
        tracing::warn!("severity classification cut by the deadline; using warning");
        fill_unclassified(&mut found);
    }
    // Returns by the deadline on its own: no call starts in its last `ENRICH_RESERVE`. Run before
    // `apply_precedent` so the Enricher sees only the verified Finder body, not appended precedent
    // notes.
    enrich_suggestions(
        s.fast_llm(chat),
        toolbox,
        &targets.files,
        &targets.allowed,
        &mut found,
        s.deadlines.post_verify,
    )
    .await;
    // After both the classifier and enrichment, so an exception's `Info` is the severity posted
    // and the precedent note is appended after title/suggestion generation.
    for item in &mut found {
        apply_precedent(item, s.memories);
    }

    FunnelOutput {
        found,
        kept_by_origin,
        already_raised,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadlines_split_budget_55_80_93() {
        let start = Instant::now();
        let d = Deadlines::new(start, Duration::from_secs(100));
        assert_eq!(d.finder, start + Duration::from_secs(55));
        assert_eq!(d.verifier, start + Duration::from_secs(80));
        assert_eq!(d.post_verify, start + Duration::from_secs(93));
    }
}

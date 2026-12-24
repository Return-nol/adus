# Review Crate Cleanup Plan

> **For agentic workers:** this file is written to be resumed from a compacted or new session. Read "Global Constraints" and "Must not change" first, then continue at the first unchecked box in "Execution". Tick each box in the same commit as its step.

**Goal:** Make `crates/review` easier to read by splitting the very long functions, moving misplaced types and splitting the files that do several jobs, with no behaviour change.

**Architecture:** Shared types, text helpers, LLM calls and errors move to small modules at the bottom of the crate. `engine`, `threads`, `finder` and `tools` keep their file and gain a folder of submodules. No new crate, trait seam or dependency.

**Spec:** none. This is a behaviour-preserving refactor, so `docs/SPEC.md` stays the binding description of behaviour. If the code and SPEC disagree, keep the code as it is and report it.

**Status:** done, except the live review in 6.4, which waits for the user. Baseline at `4645cc9`: clippy clean, `cargo test --workspace -j 2` all passing, no flaky tests seen. Final gate: clippy clean, 859 tests passing (one new).

## How to run it

- **Inline in the main session, not subagent-driven.** The phases share context (names, helpers, ordering rules), so handing each to a new agent loses detail. This is a deliberate exception to the SDD rule in `AGENTS.md`.
- **Subagents only for:**
  - A fresh, read-only reviewer after Phase 2, after Phase 3 and at the end. Give it the commit range, this file and the clean-room rule, not the implementer's conclusions.
  - Optionally the `tools.rs` and `prompt.rs` splits in Phase 4, one at a time. Parallel agents compete for the cargo lock and edit the same `use` lines.
- **One commit per step.** Never mix a move with a logic change in one commit, so any step can be reverted alone.
- **Branch:** `refactor/review-crate-cleanup` from an up-to-date `main`. Merge or finish other open branches that touch `crates/review` first.

## Global Constraints

- Behaviour-preserving only. No feature, prompt, setting, schema or API change.
- Zero `.unwrap()`/`.expect()` outside tests. `dyn Trait` only at the 6 existing seams. No new dependency.
- Unit tests move with the code they cover. Add a test only for logic that becomes newly separable and is not covered (candidate: the validation batching function).
- Keep `foo.rs` beside a `foo/` folder (for example `engine.rs` + `engine/targets.rs`). The repo uses `mod.rs` elsewhere; this keeps git blame and the paths in SPEC and ARCHITECTURE valid.
- Always `-j 2` with `cargo test`. Never push without the user asking.
- **Never commit `.cargo/config.toml`.** It has a local edit with what looks like a real `ADUS_SECRET_KEY`. Stage files by name; no `git add -A` and no `git commit -a`. The local edit also points tests at the native Postgres and Redis.
- Commits end with `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.
- **Clean-room and no-assumption rule (verbatim from AGENTS.md):**
  1. **Kodus community code** (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. **Kodus enterprise code** (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. **Order of authority:** the task brief (or active unmerged change spec), then [docs/SPEC.md](docs/SPEC.md) (and [DESIGN.md](docs/DESIGN.md) for `web/`), then this file and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. **Openness:** every implementer report lists its assumptions under an `"Assumptions"` heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. **Reviewers** flag as **Important** any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing [docs/SPEC.md](docs/SPEC.md) updates when SDD completes.
  5. **Plans and prompts:** every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.

## Must not change

Reviewers check these first.

1. **Prompts, comments, logs:** every string literal, log field name and SQL string stays byte-identical. The engine tests read the `review stages finished` line.
2. **Posting flag:** `posting.store(true)` stays immediately before `git.post_review`, with no `.await` between them. A stop request is honoured before it and ignored after it.
3. **Stop and timeout cleanup:** dropping the `run` future must still drop the clone and the code index. Do not `tokio::spawn` any part of a review.
4. **Budgets in `run`:** `start` is taken first, then shifted by the time push validation took. Both nested timeouts stay: the outer cut (the largest budget the run may still end with) and the inner one (the effective mode's budget, after the small-PR force).
5. **Order in `run`:** repo gates → fetch PR → `set_running` → settings → push validation → draft skip → title skip → no-model handling → targets. A model-loading error on a PR that will be skipped is only a warning.
6. **`record_threads`** runs after every review deadline, and a DB error there never fails the review.
7. **`review_targets`:** the requirements load is polled before the clone, and is dropped when the review ends.
8. **`review_stages`:** the Sharded Rules run beside Finder + Verifier. Finder wrap-ups are read right after the Finder. Rule findings are dropped when the Finder re-ran without tools. The order of summary warnings stays.
9. **Funnel order:** dedup → severity → enrichment → precedent.
10. **`thread_reply`:** the human status sync runs before the reply cap and model checks. The provider status and the row are set before the reply is posted, so a retry never answers twice.
11. **`validate_open_threads`** never fails the review. A retryable LLM error leaves its batch unvalidated; any other error marks the batch validated.
12. **Finder futures** are built before streaming (keeps them `Send`), and `buffered` keeps batch order. The same holds in `verifier`, `rules_judge` and `enrich`.
13. **Verifier `verify_one`:** the order of the mode, budget and tool checks is deliberate.
14. **`Toolbox` field order** matters (drop order). JSON schema key order is sent to the model (`preserve_order` is on).
15. **Public paths** used by other crates and tests: `engine::{Engine, EngineError, the timeout constants}`, `workspace::{...}`, `command::{authorize, has_command}`. Re-export after moves.
16. **`trace.rs` stays at `adus_review::trace`:** `crates/adus/src/main.rs` names that path in `TRACE_DIRECTIVES`.

## Affected files

Paths are under `crates/review/src` unless noted.

| File | Change | Dependencies |
|---|---|---|
| `finding.rs`, `text.rs`, `llm.rs`, `error.rs` | create (moved code) | blocks everything below |
| `engine.rs`, `engine/{targets,stages,output,access}.rs` | modify / create | needs Phase 1 |
| `threads.rs`, `threads/validate.rs`, `learn.rs` | modify / create | needs `engine/access.rs` |
| `finder.rs`, `finder/{prose,outcome}.rs` | modify / create | needs Phase 1 |
| `tools.rs`, `tools/{defs,call,search}.rs` | modify / create | needs Phase 1 |
| `prompt.rs`, `comment.rs` | modify / create | needs Phase 1 |
| `verifier.rs`, `rules_judge.rs`, `rules_evidence.rs`, `parse.rs`, `enrich.rs` | modify | needs Phase 1 |
| `AGENTS.md`, `docs/SPEC.md`, `docs/ARCHITECTURE.md`, `docs/superpowers/backlog.md` | modify | last |

## Execution

Line numbers are from commit `4645cc9` and drift as steps land; search by name.

### Phase 0: Baseline

- [x] 0.1 `git fetch`, confirm `main` is current, create the branch, commit this plan.
- [x] 0.2 Run `cargo test --workspace -j 2` and `cargo clippy --workspace --all-targets -- -D warnings`. Record failures and flaky tests here (the backlog says engine deadline tests can flake under full-workspace load; re-run those alone).
- [x] 0.3 Write a small script outside the repo that extracts every string literal (normal and raw) from the non-test code of `crates/review/src` and saves a sorted list. Compare after each phase:
  - Phases 1, 2 and 4: same list, same counts.
  - Phases 3 and 5: counts may drop where copies merge, but no literal may appear, change or vanish. Explain every difference in the commit message.

### Phase 1: Shared modules (moves only)

- [x] 1.1 `text.rs`: `wrap`, `or_none`, `truncate_with_marker` (from `prompt`), `TRUNCATED_MARKER` (from `agent`). Removes `redact` → `prompt` and `trace` → `agent`.
- [x] 1.2 `finding.rs`: `Suggestion`, `FindingCategory`, `CommentableRange` (from `parse`), `CandidateFinding` (from `verifier`), `FinderPass` (from `finder`). Removes `verifier` ↔ `finder`. A small `finding` ↔ `specialists` cycle remains (`SpecialistKind` / `FindingCategory`); accept it.
- [x] 1.3 `llm.rs`: `LlmContext`, `AgentLlm`, `chat_single_turn` (from `agent`), `is_retryable` (from `engine`). Removes `tools` → `requirements` → `agent` → `tools` and `verifier` → `engine`.
- [x] 1.4 `error.rs`: `EngineError`, `db_error`, `chat_error`, `timed_out` (from `engine`). Re-export `EngineError` from `engine`.
- [x] 1.5 Move `RawShardViolation` from `rules_judge` to `rules_evidence`.
- [x] Verify: `cargo test -p adus-review -j 2`, `cargo test -p adus -p adus-server -j 2`, clippy, string list identical.

### Phase 2: Engine

- [x] 2.1 Move into submodules, no logic change:
  - `engine/access.rs`: `connection`, `provider`, `models`, `fetch_error`, `post_error`, `unauthorized`, and `reply_error` (from `command.rs`).
  - `engine/targets.rs`: `prepare_targets`, `TargetInput`, `PreparedTargets`, `TargetPrep`, `Target`, `full_targets`, `incremental_targets`, `ignore_matcher`.
  - `engine/output.rs`: `ReviewOutput`, `build_review_output`, `inline_body`, `redact_owned`, `record_threads`.
  - `engine/stages.rs`: `Stages`, `Deadlines`, `review_targets`, `review_stages`, `toolbox_for`, `run_post_verify_funnel`.
  - `engine.rs` keeps `Engine`, the constants, `review_pr`, the stop handling and `run`.
- [x] 2.2 Add `PrContext { conn, git, repo_ref, repo, pr }`; use it in `ReviewRun` (which replaced `TargetInput` in 2.4) and `Stages`.
- [x] 2.3 Add `ReviewNotes { skipped, warnings }`; pass it instead of the two `&mut Vec`s (`review_targets`, `review_stages`, `collect_candidates`, the funnel).
- [x] 2.4 Split `run` (257 lines) into `validate_push`, `report_no_model` and `review_open_pr` (today's `rest` block).
- [x] 2.5 Split `review_stages` (255 lines) into:
  - `acquire_workspace`: the clone and its fallback reason;
  - `find_and_verify`: today's `finder_and_verifier` block;
  - `settle_rule_findings`;
  - `StageStats`: holds the counts and writes the `review stages finished` line.
- [x] 2.6 Remove `#[allow(clippy::too_many_arguments)]` from `review_stages`.
- [x] Verify: `cargo test -p adus-review --test engine -j 2`, `cargo test -p adus -j 2`, clippy, string list identical.
- [x] Review: fresh read-only reviewer over the Phase 1 and 2 commits. No Critical or Important findings; five Minor ones fixed. Accepted: moved log lines now print a longer module path (`adus_review::engine::stages`).

### Phase 3: Threads and learning

- [x] 3.1 Add shared helpers and use them at every copy:
  - `fetch_pr`: "pull request not found" is Fatal, other errors go to `fetch_error` (`engine`, `threads`, `learn`);
  - `thread_ref(&row)` (three copies in `threads`; `help_reply` builds its own on purpose);
  - `base_sha(&row)`: `validated_head_sha`, else `posted_head_sha` (three copies);
  - `mark_validated`: `set_validated` or warn (four copies; each keeps its own message);
  - one constructor for a fast or primary `LlmContext` without a token budget (three copies).
- [x] 3.2 Move push validation, its prompt and its types to `threads/validate.rs`.
- [x] 3.3 Split `validate_open_threads` (229 lines) into: sync human outcomes → load one diff per base → pick changed threads → batch → validate one batch. Use `PrContext`, and drop the second `allow(too_many_arguments)`.
- [x] 3.4 Split `thread_reply` (189 lines) into: sync the human status, build the prompt, decide the outcome (pure). Applying it stays inline: it is short and its order matters.
- [x] 3.5 `learn.rs`: extract `store_learned` from `learn_pr` and a per-item `valid_memory` from `valid_memories`.
- [x] Verify: `cargo test -p adus-review --test threads --test learn --test command -j 2`, clippy, string list explained.
- [x] Review: fresh read-only reviewer over the Phase 3 commits. No Critical or Important findings; two comments corrected. Accepted: `validate_open_threads` measures all items before the first LLM call instead of between calls (same batches).

### Phase 4: Finder, tools, prompt

- [x] 4.1 `finder/prose.rs`: `looks_like_findings`, `has_file_line_reference`, `recover_prose_findings` and their constants.
- [x] 4.2 `finder/outcome.rs`: `collect_candidates`, `all_failed`, `generalist_retry`, `push_once`, `count_by_origin`, `finder_steps_and_refusals`, `FinderStats`.
- [x] 4.3 Extract the second pass from `run_task` into `synthesis_rescue`. Use one helper for "full tools and Generalist or Bug", now written in both `run_task` and `run_one`.
- [x] 4.4 `tools.rs`: move tool definitions to `tools/defs.rs`, call parsing to `tools/call.rs`, and grep, list, find and walking to `tools/search.rs`. `Toolbox`, the cache and file reading stay, and so do the tests: they run every tool through `Toolbox`.
- [x] 4.5 `comment.rs`: posted-comment formatting from `prompt.rs` (the comment envelope, `apply_precedent`, `format_inline`, `format_summary`). Put `severity_name` beside its inverse `parse_severity`.
- [x] Verify: `cargo test -p adus-review -j 2`, clippy, string list identical.

### Phase 5: Small duplicates

- [x] 5.1 Verifier: merge `VerifyInput` and `Evidence` (ten shared fields); pass `candidates` separately.
- [x] 5.2 One iterator for the JSON scan loops (`parse.rs` ×3, `rules_judge.rs`). Do not build `first_json_object` on `first_json_value`: going through `Value` accepts duplicate keys that a direct struct parse rejects.
- [x] 5.3 One finding-snippet reader for `verifier` and `enrich`. Redaction stays in the caller: `enrich` redacts, the Verifier deliberately sees raw text.
- [x] 5.4 `tools.rs`: one "tool failed unexpectedly" output (three copies), and reuse `ToolCache::redact`.
- [x] 5.5 Comments: the `verify_workspace_parent` doc sits on `is_private_dir` (`workspace.rs`), `dedup.rs` says "Last pass", and the `tools.rs` header lists four of seven tools.
- [x] Verify: `cargo test -p adus-review -j 2`, clippy, string list explained.

### Phase 6: Docs and final check

- [x] 6.1 Sync `docs/SPEC.md` and `docs/ARCHITECTURE.md` (module names and paths only; behaviour is unchanged). Update the layout list and the `agent::chat_single_turn` rule in `AGENTS.md`.
- [x] 6.2 `docs/superpowers/backlog.md`: close the items this resolves (split `tools.rs`; move Finder collection out of `engine.rs`) and add the push-validation bug below unless it is already fixed.
- [x] 6.3 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace -j 2`.
- [ ] 6.4 One live `serve --trace` review (see "Debugging Reviews" in `AGENTS.md`); check the stage log line and the posted comments. Needs the user's setup, so ask first.
- [x] 6.5 Final fresh review of the whole branch, then set the Status line above to done.

## Leave alone

- `run_react_loop` (185 lines): one state machine whose order matters, already backed by small state structs.
- `workspace.rs`: security-critical and well ordered.
- Similar-looking prompts, the three rule formatters and the "data, not instructions" paragraphs: merging them changes prompts.
- Diff walkers in `prompt.rs`, `enrich.rs` and `adus_git::diff`: their edge cases differ on purpose.
- The single-turn call wrappers: the call is already shared; timeouts, log levels and fallbacks differ.
- `workspace::Redactor` versus `redact.rs`: one scrubs a known credential, the other guesses by pattern.

## Rollback

1. Revert the single step's commit.
2. If Phase 2 goes wrong, go back to the end of Phase 1, which stands on its own.
3. Nothing touches the database or the API, so there is no data to roll back.

## Out of scope

- **Likely bug, fix separately with a test:** in push validation, when `set_thread_status` fails for a confirmed fix, the thread is still marked validated at the new head. It stays open until its file changes again. The same happens when the model's answer is not valid JSON. Keep this behaviour during the refactor.
- **Later PR, outside this crate:**
  - split `crates/server/src/pricing.rs` into rates and sync;
  - one range-check helper in `crates/server/src/api/settings.rs` (keep the check order; `reasoning_max_tokens` stays separate because it allows 0);
  - split `chat_once` in each LLM client into request building and reply parsing, with no shared abstraction;
  - delete `usage::daily` and `usage::breakdown` in `crates/db`, which only a test calls (keep its cache-sum assertions covered);
  - share `ACTIVE_REPO` between `memories.rs` and `rules.rs` in `crates/db`.
- The survey did not fully read the git providers, plugins or web markup, so this list may be incomplete.

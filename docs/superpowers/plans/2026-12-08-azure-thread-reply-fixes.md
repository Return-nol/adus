# Azure Thread Reply Fixes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Answer Azure thread replies posted through the API, show a real Azure status for "by design", run waiting comment jobs before waiting reviews, and release as 0.6.1.

**Architecture:** Three independent one-spot changes: the Azure comment webhook parser (`crates/server/src/webhooks.rs`), the Azure `set_thread_status` wire mapping (`crates/git/src/azure.rs`), and the worker's lock-busy retry delay (`crates/adus/src/worker.rs`). Then docs and the version bump.

**Tech Stack:** Rust (tokio, serde_json, wiremock, Redis-backed worker tests).

**Spec:** `docs/superpowers/specs/2026-12-08-azure-thread-reply-fixes-design.md`

## Global Constraints

- An Azure comment is a thread reply when `parentCommentId > 0` **or** comment `id > 1`; a comment carrying an `@adudu` command stays `Job::PrComment` (command path takes precedence), as today.
- Azure `set_thread_status` sends `"wontFix"` for `ThreadStatus::ByDesign`. `review_threads` still records `ByDesign`; `human_outcome` still reads `"byDesign"`. GitHub unchanged.
- Lock busy: `Job::PrComment` and `Job::ThreadReply` retry after **5 s**; `Job::ReviewPr` and `Job::LearnPr` after **30 s**. Attempt is not incremented (unchanged).
- Version: workspace `0.6.1` in `Cargo.toml` (line 6) and `Cargo.lock` (`cargo update --workspace --offline`).
- Cargo tests run with `-j 6` (fall back to `-j 2` on os error 1455 / linker OOM). `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings` must pass.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never push.
- **Clean-room and no-assumption rule (verbatim from AGENTS.md):**
  1. **Kodus community code** (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. **Kodus enterprise code** (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. **Order of authority:** the task brief (or active unmerged change spec), then [docs/SPEC.md](docs/SPEC.md) (and [DESIGN.md](docs/DESIGN.md) for `web/`), then this file and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. **Openness:** every implementer report lists its assumptions under an `"Assumptions"` heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. **Reviewers** flag as **Important** any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing [docs/SPEC.md](docs/SPEC.md) updates when SDD completes.
  5. **Plans and prompts:** every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.

## Review Focus

- A non-command reply in a thread Adus did not open (human thread, `id > 1`) now becomes `ThreadReply`: `thread_reply` must still stay silent unless it mentions `@adudu` (help) — same visible behaviour as the old `PrComment` path. Pinned in Task 1.
- `@adudu review` typed as a reply inside a thread (`id > 1`) must still be `PrComment`. Pinned in Task 1.
- A comment payload without `id` (or non-numeric) must not panic and falls back to the `parentCommentId` rule. Pinned in Task 1.
- An Azure thread a human set to `byDesign` before this change is still read as `ByDesign` (existing `get_thread_maps_status` / `human_outcome` coverage, unchanged).
- A busy `LearnPr` keeps 30 s. Pinned in Task 3.

---

### Task 1: Azure API replies become thread replies

**Files:**
- Modify: `crates/server/src/webhooks.rs` (`azure_comment`, ~line 329; unit tests `azure_reply_in_thread`, ~line 695)

**Interfaces:**
- Produces: none for later tasks.

- [ ] **Step 1: Extend `azure_reply_in_thread`**

Using `fixture(AZ_PR_COMMENT_REPLY)` (comment `id` 2, `parentCommentId` 1, content without a command):
- `parentCommentId` set to `0` → still `Some(Job::ThreadReply { thread_id: "5", comment_id: "2", .. })`.
- `parentCommentId` removed from the object → same `ThreadReply`.
- the existing "first comment of a thread" case sets **both** `parentCommentId` 0 **and** `id` 1 → `Some(Job::PrComment { .. })`.
- `parentCommentId` 0, `id` 2, content `"@adudu review"` → `Some(Job::PrComment { .. })`.
- `parentCommentId` 0, `id` removed → `Some(Job::PrComment { .. })` (no panic).

- [ ] **Step 2: Run, expect FAIL** on the `parentCommentId` 0 / missing cases

Run: `cargo test -p adus-server -j 6 --lib webhooks::tests::azure_`
Expected: `azure_reply_in_thread` fails (got `PrComment`, expected `ThreadReply`).

- [ ] **Step 3: Change the reply condition in `azure_comment`**

Reply when `comment["parentCommentId"].as_i64().is_some_and(|p| p > 0) || comment["id"].as_i64().is_some_and(|id| id > 1)`, still `&& !has_command(text)`. Add a one-line comment: Azure numbers comments per thread from 1, and API replies may omit `parentCommentId`.

- [ ] **Step 4: Run all webhook tests, expect PASS**

Run: `cargo test -p adus-server -j 6 webhook`
Expected: all pass. If another existing test feeds `AZ_PR_COMMENT` (comment `id` 2) with non-command content and expects `PrComment`, set its `id` to 1 — do not weaken the new rule.

- [ ] **Step 5: Commit** — `fix(server): treat Azure comments after the first in a thread as replies`

### Task 2: "By design" shows as Won't fix on Azure

**Files:**
- Modify: `crates/git/src/azure.rs:1034-1039` (`set_thread_status`)
- Test: `crates/git/tests/azure.rs:1123` (`set_thread_status_patches_status`)

**Interfaces:**
- Produces: none.

- [ ] **Step 1: Change the expectation** — in `set_thread_status_patches_status`, the `ThreadStatus::ByDesign` row expects wire `"wontFix"`.
- [ ] **Step 2: Run, expect FAIL** — `cargo test -p adus-git -j 6 --test azure set_thread_status_patches_status` (wiremock body mismatch / expectation not met).
- [ ] **Step 3: Map `ThreadStatus::WontFix | ThreadStatus::ByDesign => "wontFix"`** with a one-line comment that the Azure PR UI no longer offers `byDesign` (it shows "Unknown"). Leave `human_outcome` in `crates/review/src/threads.rs` untouched.
- [ ] **Step 4: Run `cargo test -p adus-git -j 6 --test azure`**, expect PASS.
- [ ] **Step 5: Commit** — `fix(git): send wontFix for by-design threads on Azure`

### Task 3: Comment jobs retry a busy PR after 5 s

**Files:**
- Modify: `crates/adus/src/worker.rs` (`LOCK_BUSY_DELAY` ~line 36, busy branch ~line 213-218)
- Test: `crates/adus/tests/worker.rs:355` (`lock_busy_requeues_without_consuming_attempt`)

**Interfaces:**
- Produces: `fn busy_delay(job: &Job) -> Duration` (private to `worker.rs`).

- [ ] **Step 1: Update the test** — iterate `(job, expected_secs)` over `(comment, 5.0)`, `(reply, 5.0)`, `(review_job(repository_id, 4), 30.0)`, `(Job::LearnPr { repository_id, pr_number: 4 }, 30.0)`; assert `(expected - 1.0..=expected + 0.5).contains(&due_in)`. Keep every other assertion.
- [ ] **Step 2: Run, expect FAIL** — `cargo test -p adus -j 6 --test worker lock_busy` (comment job due in ~30 s, not ~5 s). Needs dev Redis (`docker compose -f docker-compose.dev.yml -p adus-dev up -d`).
- [ ] **Step 3: Implement** — replace `LOCK_BUSY_DELAY` with `LOCK_BUSY_DELAY_COMMENT: Duration = 5 s` and `LOCK_BUSY_DELAY: Duration = 30 s` (keep the name for the 30 s one), add `busy_delay(job)` matching `PrComment | ThreadReply` → 5 s, else 30 s, use it in `queue.retry`, and log the delay in the existing `pr_busy` line instead of the hard-coded "30 s" (e.g. `retry_in_s = …`, message "pull request busy; retrying").
- [ ] **Step 4: Run `cargo test -p adus -j 6 --test worker`**, expect PASS.
- [ ] **Step 5: Commit** — `fix(adus): retry busy comment jobs after 5 s so they run before waiting reviews`

### Task 4: Docs, spec status, and version 0.6.1

**Files:**
- Modify: `docs/SPEC.md` (§5 line ~165 Azure webhook reply rule; §5 line ~175 `set_thread_status` Azure note; §7 line ~239 busy delay; §10 new row)
- Modify: `docs/superpowers/specs/2026-12-08-azure-thread-reply-fixes-design.md` (`Status: implemented`)
- Modify: `Cargo.toml:6`, `Cargo.lock`

- [ ] **Step 1: SPEC.md**
  - §5 Azure webhooks: "A `ms.vss-code.git-pullrequest-comment-event` whose comment is not the thread's first (`parentCommentId > 0` or comment `id > 1`; API replies may omit `parentCommentId`) enqueues `Job::ThreadReply` …".
  - §5 `set_thread_status`: Azure sends `wontFix` for `ByDesign` (the Azure PR UI has no "By design" and shows `byDesign` as Unknown); Adus still records `by_design`.
  - §7: "Lock busy → `queue.retry` without incrementing attempt (5 s for `PrComment`/`ThreadReply`, so they run before a waiting review; 30 s otherwise)."
  - §10: row `2026-12-08 | [2026-12-08-azure-thread-reply-fixes-design.md](superpowers/specs/2026-12-08-azure-thread-reply-fixes-design.md) | **Implemented in full**. …` summarising the three changes.
- [ ] **Step 2: Mark the spec `Status: implemented`.** `docs/ARCHITECTURE.md:165` (Per-PR Serialization) states "a 30 s delay": change to "5 s for `PrComment`/`ThreadReply`, 30 s otherwise".
- [ ] **Step 3: Bump** — `sed -i '6s/0.6.0/0.6.1/' Cargo.toml && cargo update --workspace --offline`; `git diff --stat` shows `Cargo.toml` and `Cargo.lock` only (9 workspace crates).
- [ ] **Step 4: Full verification** — `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -j 6 -- -D warnings`, `cargo test --workspace -j 6`. Expected: 0 failures.
- [ ] **Step 5: Commit** — `docs: sync SPEC.md for Azure thread reply fixes` and `chore: bump version to 0.6.1` (two commits).

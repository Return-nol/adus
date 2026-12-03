# Stop a Running Review Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a signed-in user stop a `queued` or `running` review from the Reviews page. The review stops within about 2 s, posts nothing on the PR, and ends `cancelled`.

**Architecture:**
- The API marks the review row (`cancel_requested_at`, `cancelled_by`).
- `Engine::review_pr` races `run` against a watcher that reads that mark every `cancel_poll` (2 s), and drops `run` when the mark is set. This is the same drop path the existing backstop timeout uses.
- A posting flag, raised just before `post_review`, makes later stop requests no-ops.
- The worker and the queue do not change.

**Tech Stack:** Rust (tokio, sqlx runtime queries, axum), Postgres migration, SvelteKit 5 + shadcn-svelte.

**Spec:** `docs/superpowers/specs/2026-12-03-stop-running-review-design.md`

## Global Constraints

- Migration file: `migrations/0013_review_cancel.sql`:
  - `ALTER TYPE review_status ADD VALUE 'cancelled'`;
  - `reviews.cancel_requested_at timestamptz NULL`;
  - `reviews.cancelled_by uuid NULL REFERENCES users(id) ON DELETE SET NULL`.
- Watcher interval: `pub const CANCEL_POLL: Duration = Duration::from_secs(2)` in `crates/review/src/engine.rs`. Production uses it; tests set `Engine::cancel_poll` short.
- API: `POST /api/v1/reviews/{id}/cancel`, open to any `CurrentUser`.
  - `204` when the row is `queued` or `running`;
  - `409` with code `review_not_running` for any other status;
  - `404` (`ApiError::not_found()`) for an unknown id.
  - Repeated calls keep the first `cancel_requested_at` and `cancelled_by`.
- Web copy:
  - status label `Stopped` (tone `neutral`);
  - status notes `Stopped by <email>` (or `Stopped` without a user) and `Stopping…`;
  - confirm title `Stop this review?`, text `Nothing will be posted on the pull request.`, action `Stop review`;
  - button text `Stop`.
- A stopped review never retries, never dead-letters and never writes a `failed` row. Nothing is posted on the PR, so there is no PR note.
- Rust rules (AGENTS.md):
  - runtime `sqlx::query`/`query_as`, never `query!`;
  - no `.unwrap()`/`.expect()` outside tests;
  - `ApiPath`/`ApiError` only;
  - bind `citext` columns with `::text` when selecting.
- Web rules (web/AGENTS.md):
  - imports use `#lib/...`;
  - mutations go through `api()` + `Busy`, confirms through `confirm()`;
  - no browser automation. Verify with `pnpm -C web check` and `npx @sveltejs/mcp svelte-autofixer <file>`.
- Commands: `cargo test --workspace -j 2`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`. Dev Postgres/Redis: `docker compose -f docker-compose.dev.yml -p adus-dev up -d`. Never touch the default compose project.
- **Clean-room and no-assumption rule (verbatim from AGENTS.md):**
  1. Kodus community code (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. Kodus enterprise code (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. Order of authority: the task brief (or active unmerged change spec), then docs/SPEC.md (and DESIGN.md for `web/`), then AGENTS.md and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. Openness: every implementer report lists its assumptions under an "Assumptions" heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. Reviewers flag as Important any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing docs/SPEC.md updates when SDD completes.
  5. Plans and prompts: every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.

## Review Focus

1. **A stop is requested, then `run` fails (retryable, fatal or timeout) before the watcher's next tick.** Expected: the row ends `cancelled` and `review_pr` returns `Ok`, with no retry and no `failed` row. Test: Task 2 `stop_request_wins_over_a_retryable_failure`.
2. **Stop is clicked after Adus started posting.** Expected: posting finishes and the row ends `done` with its comments. Test: Task 2 `stop_request_after_posting_started_is_ignored`.
3. **Two users click Stop, or one user clicks twice.** Expected: the second call is a no-op `204`, and the first user stays `cancelled_by`. Test: Task 1 `request_cancel_only_while_queued_or_running`.
4. **Stop is clicked as the review finishes, or the worker died after the request.** Expected: a finished row answers `409`, and a stale requested row is swept to `cancelled`, not `failed`. Tests: Task 3 `cancel_rejects_finished_and_unknown_reviews` and Task 1 `fail_stale_records_cancelled_when_stop_was_requested`.
5. **The status filter and the sheet meet the new status.** Expected: `?status=cancelled` returns stopped reviews, and the sheet and the row show `Stopped by <email>`. Tests: Task 3 `cancel_marks_a_running_review_for_stopping` (filter and fields); Task 4 is verified by `pnpm -C web check` (the `Record<ReviewStatus, …>` maps fail type-checking without `cancelled`).

---

### Task 1: Schema and review DB functions

**Files:**
- Create: `migrations/0013_review_cancel.sql`
- Modify: `crates/db/src/reviews.rs` (`ReviewStatus`, `Review`, `COLUMNS`, `fail_stale`, `HistoryRow`, `history`, new functions, tests module)

**Interfaces:**
- Produces:
  - `ReviewStatus::Cancelled` (serde and sqlx `cancelled`).
  - `Review.cancel_requested_at: Option<DateTime<Utc>>` and `Review.cancelled_by: Option<Uuid>`, both in `COLUMNS`.
  - `pub enum CancelRequest { Requested, NotRunning, NotFound }` (`Debug, Clone, Copy, PartialEq, Eq`).
  - `pub async fn request_cancel(pool: &PgPool, id: Uuid, user_id: Uuid) -> Result<CancelRequest>`: only for `queued`/`running` rows, and keeps the first `cancel_requested_at`/`cancelled_by` on repeats.
  - `pub async fn cancel_requested(pool: &PgPool, id: Uuid) -> Result<bool>`: `false` for a missing row.
  - `HistoryRow.cancel_requested: bool` (`cancel_requested_at IS NOT NULL`) and `HistoryRow.cancelled_by: Option<String>` (the user's email via `LEFT JOIN users`, selected as `::text`).
  - `fail_stale` sets `status = 'cancelled'`, `error = NULL` for stale rows that have `cancel_requested_at`, and `failed` as before for the rest. It returns the total count.

- [ ] **Step 1: Write the failing tests** in the `tests` module of `crates/db/src/reviews.rs`, reusing `repo()`/`new()` and creating a user with `crate::users`' existing insert function:

```rust
#[sqlx::test(migrations = "../../migrations")]
async fn request_cancel_only_while_queued_or_running(pool: PgPool) {
    // queued row -> Requested; running row -> Requested; done row -> NotRunning;
    // Uuid::new_v4() -> NotFound.
    // A second request_cancel on the running row by another user -> Requested, and the row
    // keeps the first user in cancelled_by and the first cancel_requested_at.
    // cancel_requested(running) == true, cancel_requested(done) == false,
    // cancel_requested(Uuid::new_v4()) == false.
}

#[sqlx::test(migrations = "../../migrations")]
async fn fail_stale_records_cancelled_when_stop_was_requested(pool: PgPool) {
    // Two old running rows (40 min, as in fail_stale_marks_only_old_unfinished_rows), one
    // with request_cancel. fail_stale == 2; the requested row is Cancelled with error None
    // and finished_at set; the other is Failed with "interrupted (no progress for 35 min)".
}
```

- [ ] **Step 2: Run them and check that they fail**

Run: `cargo test -j 2 -p adus-db reviews::tests`
Expected: compile errors (no `request_cancel`, `CancelRequest`, `ReviewStatus::Cancelled`).

- [ ] **Step 3: Write the migration and implement the functions above** in `crates/db/src/reviews.rs`. `request_cancel` makes one conditional `UPDATE … WHERE id = $1 AND status IN ('queued','running') RETURNING id` using `COALESCE` for the first values. When no row is returned, it runs an existence `SELECT` to choose between `NotRunning` and `NotFound`.

- [ ] **Step 4: Run the db tests and check that they pass**

Run: `cargo test -j 2 -p adus-db`
Expected: all pass, `lifecycle_last_done_and_list` and `fail_stale_marks_only_old_unfinished_rows` included.

- [ ] **Step 5: Commit**

```bash
git add migrations/0013_review_cancel.sql crates/db/src/reviews.rs
git commit -m "feat(db): review cancel requests and the cancelled status"
```

### Task 2: Engine stops a review on request

**Files:**
- Modify:
  - `crates/review/src/engine.rs` (`Engine` struct, `review_pr`, `run`, new watcher fn, `CANCEL_POLL`);
  - `crates/adus/src/main.rs` and `crates/adus/tests/worker.rs` (Engine literal);
  - `crates/review/tests/common/mod.rs` (Engine literal; `FakeGitState.post_started: bool` and `FakeGitState.post_review_delay: Duration`).
- Test: `crates/review/tests/engine.rs`

**Interfaces:**
- Consumes: `reviews::cancel_requested` and `ReviewStatus::Cancelled` (Task 1).
- Produces:
  - `pub const CANCEL_POLL: Duration` (2 s), and `pub cancel_poll: Duration` on `Engine`, set to `CANCEL_POLL` in `main.rs` and in both test literals;
  - the `review_pr` behaviour below. Its signature does not change.

Behaviour:
- `review_pr` selects over the backstop-timed `run` and `wait_for_stop(review_id, &posting)`.
- `wait_for_stop` ticks every `cancel_poll`. On each tick it skips (stays pending) once `posting` is true, logs and continues on a DB error, and returns when `cancel_requested` is true.
- **On a stop:** `reviews::finish(…, ReviewStatus::Cancelled, 0, None, None)`, log `tracing::info!(%review_id, "review stopped on request")`, and return `Ok(Some(review_id))`.
- **On `Err(e)` from `run`:** first check `cancel_requested` once. If it is true, finish as `Cancelled` and return `Ok(Some(review_id))`. Otherwise use today's path.
- `posting: AtomicBool` is passed into `run` and stored `true` immediately before `git.post_review(…)`.

- [ ] **Step 1: Write the failing tests** in `crates/review/tests/engine.rs`. Spawn `review_pr` with `tokio::spawn` on a cloned engine handle (or `tokio::join!` with a helper future), and wait for the row by polling `latest(&pool)` every 20 ms:

```rust
#[sqlx::test(migrations = "../../migrations")]
async fn stop_request_cancels_a_running_review(pool: PgPool) {
    // setup_files(PATCH_234); pr_diff_delay = 30 s; cancel_poll = 50 ms.
    // Wait until latest row is Running, then reviews::request_cancel(row.id, user).
    // review_pr returns Ok(Some(row.id)) within 5 s; row: Cancelled, comments_posted 0,
    // finished_at set, error None; s.git.state().reviews is empty.
}

#[sqlx::test(migrations = "../../migrations")]
async fn stop_request_after_posting_started_is_ignored(pool: PgPool) {
    // A normal reviewable PR with a fake finding (copy the setup of an existing posting
    // test); post_review_delay = 1 s; cancel_poll = 50 ms.
    // Wait until s.git.state().post_started, then request_cancel.
    // Result Ok; row Done; s.git.state().reviews.len() == 1.
}

#[sqlx::test(migrations = "../../migrations")]
async fn stop_request_wins_over_a_retryable_failure(pool: PgPool) {
    // get_pr_delay = 500 ms; get_pr_error = Some(GitError::Http("reset".into()));
    // cancel_poll = 60 s (the watcher never ticks). Request the stop while the row is Queued.
    // review_pr returns Ok(Some(id)); row Cancelled (not deleted, not Failed).
}
```

The fake's `post_review` sets `post_started = true`, then sleeps `post_review_delay` (default `Duration::ZERO`), then does what it does today. A user for `request_cancel` comes from `adus_db::users`' insert.

- [ ] **Step 2: Run them and check that they fail**

Run: `cargo test -j 2 -p adus-review --test engine stop_request`
Expected: compile error on `cancel_poll`, then (once the field exists) the first test hangs until the 30 s delay and asserts `Done`/`Failed` instead of `Cancelled`.

- [ ] **Step 3: Implement the behaviour above** in `crates/review/src/engine.rs`, and add `cancel_poll` to the three Engine literals.

- [ ] **Step 4: Run the review and worker suites and check that they pass**

Run: `cargo test -j 2 -p adus-review && cargo test -j 2 -p adus`
Expected: all pass, the existing timeout tests (`slow_review_times_out_and_is_marked_failed`, `generalist_fetch_phase_is_bounded_by_its_own_budget`) included.

- [ ] **Step 5: Commit**

```bash
git add crates/review/src/engine.rs crates/review/tests crates/adus/src/main.rs crates/adus/tests/worker.rs
git commit -m "feat(review): stop a running review when a stop is requested"
```

### Task 3: Cancel endpoint and list fields

**Files:**
- Modify: `crates/server/src/api/reviews.rs`
- Test: `crates/server/tests/reviews.rs`

**Interfaces:**
- Consumes: `reviews::request_cancel`, `CancelRequest`, and `HistoryRow.cancel_requested`/`cancelled_by` (Task 1).
- Produces:
  - route `.route("/reviews/{id}/cancel", post(cancel))`, with handler `async fn cancel(CurrentUser(user): CurrentUser, State(state): State<AppState>, ApiPath(id): ApiPath<Uuid>) -> Result<StatusCode, ApiError>`, mapping `Requested` → `204`, `NotRunning` → `ApiError::conflict("review_not_running", "the review is not queued or running")`, and `NotFound` → `ApiError::not_found()`;
  - `ReviewJson.cancel_requested: bool` and `ReviewJson.cancelled_by: Option<String>`.

- [ ] **Step 1: Write the failing tests** in `crates/server/tests/reviews.rs`, reusing `setup_admin`, `login_as_user`, `add_repo`, `add_review`, and `common::post_empty`:

```rust
#[sqlx::test(migrations = "../../migrations")]
async fn cancel_marks_a_running_review_for_stopping(pool: PgPool) {
    // Role user cookie; a running review.
    // POST /api/v1/reviews/{id}/cancel -> 204; the same again -> 204.
    // GET /api/v1/reviews -> item.cancel_requested == true,
    //   item.cancelled_by == "u@example.com".
    // UPDATE that row to status 'cancelled' in SQL; GET /api/v1/reviews?status=cancelled
    //   returns exactly that review.
}

#[sqlx::test(migrations = "../../migrations")]
async fn cancel_rejects_finished_and_unknown_reviews(pool: PgPool) {
    // done review -> 409 with error.code "review_not_running";
    // random uuid -> 404; no cookie -> 401.
}
```

- [ ] **Step 2: Run them and check that they fail**

Run: `cargo test -j 2 -p adus-server --test reviews cancel_`
Expected: FAIL (`405`/`404` from the router, and missing JSON fields).

- [ ] **Step 3: Implement the route, the handler and the two JSON fields** as specified in Interfaces.

- [ ] **Step 4: Run the server suite and check that it passes**

Run: `cargo test -j 2 -p adus-server`
Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add crates/server/src/api/reviews.rs crates/server/tests/reviews.rs
git commit -m "feat(server): POST /reviews/{id}/cancel and stop fields in the review list"
```

### Task 4: Stop button and the Stopped status in the dashboard

**Files:**
- Modify:
  - `web/src/lib/components/reviews/review.ts`;
  - `web/src/routes/(app)/reviews/+page.svelte`;
  - `web/src/lib/components/reviews/review-sheet.svelte`.

**Interfaces:**
- Consumes: `POST /reviews/{id}/cancel` and the fields `cancel_requested: boolean` and `cancelled_by: string | null` (Task 3).
- Produces, in `review.ts`:
  - `ReviewStatus` gains `'cancelled'`;
  - `reviewStatuses` lists it last;
  - `statusMeta.cancelled = { label: 'Stopped', tone: 'neutral' }`;
  - `Review` gains the two fields;
  - `statusNote(r)` returns `` `Stopped by ${r.cancelled_by}` `` (or `'Stopped'` when it is `null`) for `cancelled`, and `'Stopping…'` for `queued`/`running` with `cancel_requested`.

- [ ] **Step 1: Update `review.ts`** as listed in Interfaces.

- [ ] **Step 2: Add the Stop button to the status cell** of `+page.svelte`, below the pill and note.
  - Show it only when `(r.status === 'queued' || r.status === 'running') && !r.cancel_requested`.
  - Use `<Button variant="ghost" size="sm">` with `RiStopCircleLine` and the text `Stop`, `disabled={busy.has(r.id)}`.
  - The row's click handler already ignores `button` targets.
  - `onclick` calls `confirm({ title: 'Stop this review?', text: 'Nothing will be posted on the pull request.', action: 'Stop review', run: () => busy.run(r.id, () => api('POST', `/reviews/${r.id}/cancel`)) })`, with `const busy = new Busy()`.
  - Keep the existing 15 s poll. It already runs while a row is `queued`/`running`.

- [ ] **Step 3: In `review-sheet.svelte`, add a `cancelled` outcome banner** next to the `failed`/`skipped`/`done` branches, in the neutral style of the `skipped` branch, with the text `` `${statusNote(review)}. Nothing was posted on the pull request.` ``

- [ ] **Step 4: Verify**

Run: `pnpm -C web check` and `npx @sveltejs/mcp svelte-autofixer web/src/routes/(app)/reviews/+page.svelte` (and the sheet).
Expected: `svelte-check found 0 errors`, and no autofixer issues. Do not use browser automation.

- [ ] **Step 5: Commit**

```bash
git add web/src/lib/components/reviews web/src/routes/(app)/reviews
git commit -m "feat(web): stop a queued or running review from the Reviews page"
```

### Task 5: Sync docs and mark the spec implemented

**Files:**
- Modify:
  - `docs/SPEC.md`: §2.1 migrations `0001..0013`; §3.1 the `reviews` columns, the `review_status` value and migration 0013; §4.3 the endpoint and the new list fields, with `cancelled` in the `status` filter list; §7 `fail_stale` cancelled rule and the stop watcher; §9 the Reviews page Stop button; §10 a row for this spec;
  - `docs/ARCHITECTURE.md`: the review lifecycle at lines ~162-180, where a stop request ends `cancelled` with an ack, and the `fail_stale` note in the Mermaid flow if it names statuses;
  - `AGENTS.md`: `migrations/ (0001..0013)`;
  - `docs/superpowers/specs/2026-12-03-stop-running-review-design.md`: set `Status: implemented`.

- [ ] **Step 1: Make the doc edits listed above.** Describe the behaviour as built, and note any deviation from the spec at the top of the spec file.

- [ ] **Step 2: Full verification**

Run: `cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace -j 2 && pnpm -C web check`
Expected: clean clippy, all tests pass, 0 web errors.

- [ ] **Step 3: Commit**

```bash
git add docs AGENTS.md
git commit -m "docs: sync SPEC and ARCHITECTURE for stopping a running review"
```

# Stop a running review from the dashboard

Date: 2026-12-03 · Status: implemented

## Implementation deviations

The code follows this design. Only these details differ or were left open; where a section differs, the code and [SPEC.md](../../SPEC.md) (§§3.1, 4.3, 7, 9) are right.

- `cancel_requested` in the list API is also `true` for an already `cancelled` row; the web uses it only to hide the Stop button and to show `Stopping…` on `queued`/`running` rows.
- A row ended by a stop (engine or stale sweep) has `error` left `NULL`.
- The confirm text reads "No review will be posted on the pull request." (the design abbreviates it to "PR"), and the sheet banner says "No review was posted on the pull request.", not "Nothing": push-validation replies and the no-model comment can be posted before a stop lands.
- A stop after posting began does not win over a post failure: the row is `failed`, because threads may already be on the PR.
- The posting flag is an `AtomicBool` passed into `run` (left to the builder); the watcher re-checks it after its DB read.

## Why

Someone types `@adudu review` on a very large PR by accident. The review then runs for many minutes and spends LLM tokens on a review nobody wanted. Today the only stop is the job timeout (33 min). Users need a manual Stop on the dashboard.

## Goals

- A **Stop** button on the Reviews page for a review that is `queued` or `running`.
- The review stops within about 2 seconds and posts nothing on the PR.
- The row ends with the new status `cancelled`, and records who stopped it and when.
- A stopped review is not retried. A later push or `@adudu review` reviews the PR as usual.

## Non-goals

- No `@adudu stop` command on the PR.
- No automatic cancel of an older review when a new push arrives.
- Jobs waiting in Redis without a review row (PR busy, retry backoff) are not shown and cannot be stopped.
- No note on the PR when a review is stopped (decided: keep the PR clean).

## Anti-goals

- A PR must never end up with half a review. Once Adus starts posting, a stop request is ignored and the review ends `done`.
- A stop must never trigger a retry, a dead letter or a `failed` row.

## Approaches

- **A. DB flag + watcher in the engine (chosen).** The API sets `cancel_requested_at` on the review row. `Engine::review_pr` races `run` against a watcher that reads the row every 2 s, and drops `run` when a stop is requested. The existing timeout already stops a review this way: the clone is deleted and code-index tasks are aborted. This needs no worker or queue change, works when web and worker are separate processes (shared DB), and reuses a tested path. Cost: up to 2 s delay, and one primary-key `SELECT` every 2 s per running review (at most `ADUS_WORKERS`, default 2).
- **B. Redis key + worker aborts the job task.** Rejected. The worker does not know the review id, so it cannot record the row. A leftover key can stop the next review of the same PR, `thread_reply` jobs would need a filter, and there is no guard while posting.
- **C. Cancellation token through every stage.** Rejected. It changes many signatures, waits for an in-flight LLM call (which can take minutes), and still needs a DB or Redis signal to fire the token.
- `LISTEN/NOTIFY` instead of polling was rejected: it is more complex, and it does not work through Neon's transaction-mode pooler.

## Design

- **Schema (migration `0013`):**
  - add the value `cancelled` to the `review_status` enum;
  - add `reviews.cancel_requested_at timestamptz NULL`;
  - add `reviews.cancelled_by uuid NULL REFERENCES users(id) ON DELETE SET NULL`.
- **API:** `POST /api/v1/reviews/{id}/cancel`.
  - Open to any logged-in user (`CurrentUser`, Admin or User). A stop destroys nothing, and the review can be run again.
  - `204`: the row is `queued` or `running`. Sets `cancel_requested_at = now()` and `cancelled_by` when not yet set. Repeated calls are idempotent.
  - `409 review_not_running`: the row has any other status.
  - `404`: the row does not exist.
  - Errors use `ApiError`; the handler uses `ApiPath`.
- **Engine (`review_pr`):**
  - A `tokio::time::interval(2 s)` watcher reads `cancel_requested_at` for `review_id`. `review_pr` selects over `run`, the backstop timeout and the watcher.
  - When a stop is seen, `run` is dropped and the row is finished as `cancelled` with 0 comments. `review_pr` returns `Ok(Some(review_id))`, so the worker acks the job.
  - **Point of no return:** `run` raises a flag just before `post_review`. The watcher ignores stop requests after that, and the review finishes as usual (`done`).
  - A DB error in the watcher is logged and the watcher keeps going. The review is never failed because of it.
  - **A stop wins over a failure:** when `run` ends with an error (retryable, fatal or timeout) and a stop was requested before posting began, the row is finished as `cancelled` and `review_pr` returns `Ok`. Otherwise a retryable error would delete the row and retry the job, and the stop would be lost.
- **Stale sweep:** `fail_stale` marks a stale `queued`/`running` row as `cancelled` instead of `failed` when `cancel_requested_at` is set. This covers a worker that died after the request.
- **List API and web:**
  - Each review in `GET /reviews` carries `cancel_requested` (bool) and `cancelled_by` (the user's email, or `null`). Users have no other display name.
  - `ReviewStatus` in `web/src/lib/components/reviews/review.ts` gets `cancelled`, with a neutral tone and the label "Stopped", and `statusNote` says "Stopped by <name>".
  - Rows that are `queued` or `running` show a **Stop** button. Clicking it does not open the row's sheet, and it opens a short confirm: "Stop this review? No review will be posted on the PR."
  - After a `204`, the row shows "Stopping…" until the existing polling shows `cancelled` (or `done` when it was too late).
- **Docs:** `docs/SPEC.md` (reviews status, API, migration list), and `docs/ARCHITECTURE.md` where the review lifecycle and timeouts are described.

## Left to the builder

- Where the posting flag lives: an `AtomicBool` passed into `run`, or a `watch` channel.
- Exact test layout. Reuse `crates/review/tests/common` and `crates/server/tests/common`.
- How the web confirm is built, within `web/AGENTS.md` and `DESIGN.md`.

## Calls made without asking

- Any logged-in user can stop a review.
- The Stop button is in the row, not only in the review sheet.
- A stop that comes after posting started is ignored, and the review ends `done`.
- The stale sweep records `cancelled` when a stop was requested.

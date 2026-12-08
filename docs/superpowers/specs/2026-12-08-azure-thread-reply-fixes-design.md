# Azure thread replies: API replies, "by design" status, replies before reviews

Date: 2026-12-08 · Status: implemented

## Why

Seen on Azure PR myvalue/ms-go-promo #14320:

1. Replies posted to Adus threads through the Azure REST API (by an AI agent) got no answer. The user had to type "cek" in the web UI to get one. `azure_comment` (`crates/server/src/webhooks.rs`) treats a comment as a thread reply only when `parentCommentId > 0`; an API reply without that field arrives with `0`, so it became a `pr_comment` job, found no `@adudu` command and was dropped.
2. Threads Adus closed as "by design" show the status **Unknown** in Azure. Adus sends `byDesign`, which the Azure PR UI no longer offers (checked by the user).
3. Replies waited behind reviews. While a review holds the PR lock, replies retry every 30 s, the same as a waiting `review_pr`. When the lock is released, a second review can win and the replies wait another full review.

## Goals

- A human reply in an existing Azure thread is answered whether it was posted from the UI or the API.
- Threads Adus closes as by design show a real status in Azure.
- When a review ends, waiting comment and thread-reply jobs almost always run before another waiting review.

## Non-goals

- Replies still wait while a review is running. The per-PR lock stays: two jobs never write to one PR at once.
- No change for GitHub.
- No change to push validation (named files in the code context).

## Design

1. **API replies (`azure_comment`).** A comment is a thread reply when `parentCommentId > 0` **or** its `id > 1`. Azure numbers comments per thread from 1, so `id > 1` is always a reply in an existing thread. A thread's first comment (`id == 1`, e.g. `@adudu review`) and a comment carrying a command stay `pr_comment` as today.
2. **By design on Azure.** `set_thread_status` sends `wontFix` for `ThreadStatus::ByDesign` (Azure shows "Won't fix"). Adus still records `ByDesign` in `review_threads` and in its reply text. `human_outcome` keeps reading `byDesign`, for threads set before this change.
3. **Replies before reviews (approach A).** When the PR is busy, `pr_comment` and `thread_reply` jobs retry after **5 s**; `review_pr` and `learn_pr` keep 30 s. Delayed jobs are promoted every 1 s, so 5 s holds.

## Approaches for 3

- **A. Shorter busy delay for comment jobs (chosen).** One constant and a match on the job kind. Not a hard guarantee: a review retry can land in the gap between two replies, so a reply may wait one more review. Rare, and nothing breaks.
- **B. "Waiting" marker.** A busy reply sets a Redis key; a review that takes the lock and sees it releases the lock and retries. Guaranteed order, but more code and extra Redis state with its own TTL handling. Rejected as not worth it.

## Tests

- Webhook: an Azure reply with `parentCommentId` `0` or missing and `id > 1` becomes `ThreadReply`; `id == 1` stays `PrComment`. The existing "first comment of a thread" case must set `id` to 1.
- Azure client: `ByDesign` is sent as `wontFix`.
- Worker: a busy `thread_reply` / `pr_comment` is retried with the 5 s delay, a busy `review_pr` with 30 s.

## Docs

`docs/SPEC.md`: §5 (Azure comment webhook: reply = `parentCommentId > 0` or `id > 1`; `set_thread_status` sends `wontFix` for by design), §7 (busy delay 5 s for comment jobs, 30 s otherwise), §10 entry. Mark this spec implemented.

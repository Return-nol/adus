# Backlog — deferred minor findings

Collected from the per-task and final reviews of the v1 plan, the follow-up plan (ignored files + Azure project names) and the agentic review engine plan. None blocked merge. Fix opportunistically.

## v1 plan
- Task 4: minor (deferred): body-too-large maps to 400 not 413
- Task 5: minor (deferred): session delete runs after commit (500 after applied change on failure); missing 403/401 tests for POST/PATCH users and /me*
- Task 5: minor (deferred): collapsed whitespace in UPDATE literal crates/db/src/users.rs:141
- Task 6: minor (deferred): click-through UI never browser-verified — user to test manually; loadSession error invisible on /login
- Task 7: minor (deferred): PullRequest/FileDiff/InlineComment/FileStatus lack serde derives — add when a task serializes them
- Task 9: minor (deferred): Azure post_review stops at first failed thread (dup on retry — see Task 21 note); 302-to-signin surfaces as Decode; no content size cap; Azure webhook basic-auth consumerInputs unused (URL token instead)
- Task 10: minor (deferred): PATCH token+name not atomic; set_webhook_ids error in sync_webhooks aborts loop (should become webhook_error); Unauthorized from ensure_webhooks after rotation marks connection invalid (ambiguous / stale resync race); add-repo half-built window; connection delete hard-deletes soft-deleted repos (revisit when reviews FK lands, Task 21); add-repo vs connection delete race → 500; webhook_token stored plaintext (plan-mandated TEXT; consider Cipher); N+1 repo count
- Task 11: minor (deferred): PAT stays in connection-dialog state after failed submit/cancel until reopen (clear on close); first-load failure shows empty-state text; multi-line toast collapses; no busy guard on resync/toggles; failed picks cleared; alert action label always Delete
- Task 12: minor (deferred): provider error.message forwarded verbatim (compatible server could echo key); Gemini model unescaped in URL path
- Task 13: minor (deferred): candidate_keys+get_provider not in one tx
- Task 14: minor (deferred): NULL repository (key-test pings) labelled '(deleted)' in breakdown — consider '(no repository)'; no test for upstream 4xx echoing key; no TZ-shifted session test; provider_in_use+delete not atomic; N+1 keys per provider
- Task 15: minor (deferred): key value kept in state after failed save until close; busy.delete outside finally; fail() duplicated in 4 pages (move to api.ts); chart colors near-gray; Select value='' None unverified at runtime; sidebar /token-usage→/usage fixed
- Task 16: minor (deferred): no test asserts updated_at advances; ACTIVE_REPO const duplicated in rules.rs/memories.rs; update/delete by id don't check active repo; rule_matches_path compiles glob per call (ponytail)
- Task 17: minor (deferred): no unit test for safeHttpUrl; scope dropdown includes disabled repos
- Task 18: minor (deferred): XAUTOCLAIM from 0-0 COUNT 1 scans ~10 PEL entries (fine at 2 workers); ~~jobs >15 min get reclaimed while running~~ (resolved in Task 13: `RECLAIM_IDLE` 35 min > `JOB_TIMEOUT` 31 min, compile-time assert)
- Task 18: minor (deferred): empty XPENDING after claim delivers anyway (at-least-once dup, very unlikely)
- Task 19: minor (deferred): GitHub delivery id unsigned → replay with new id bypasses dedup (accepted; optional sha256(body) key); ~~test cleanup leaks streams on failed assertion~~ (resolved in post-implementation tidy-up: `TestQueue` `Drop` guard in `crates/review/tests/command.rs`)
- Task 20: minor (deferred): first non-empty array could be an example array; title blank lines → double spaces
- Task 21: minor (deferred): 'no model configured' comment repeats on every push (plan-mandated)
- Task 21: minor (deferred): @adudu review on delete-only PR gives no visible feedback (Skipped row only)
- Task 22: minor (deferred): GitHub email fallback in authorize is dead code/latent risk (plan-mandated; doc it); blockquote escapable with bare \r and re-pings @mentions; 'please review' → Unknown; mentions inside code/quotes trigger; missing-repo path untested
- Task 23: minor (deferred): shutdown race strands a delivery until reclaim (now 35 min, +1 attempt) — alternative is_cancelled check at loop top; ~~reclaim duration not exposed for const assert~~ (resolved in Task 13: `adus_queue::RECLAIM_IDLE`)
- Task 23: minor (deferred): Azure timeout mid-post → Retryable dup threads (pre-existing; split prepare/post phases, Fatal after posting starts on Azure); panic inside review_pr leaves row running; server failure exits code 0; abort() not awaited before unlock; rows left running after 30 s shutdown grace
- Task 24: minor (deferred): repo filter omits soft-deleted repos; filter change flashes empty table
- Task 25: minor (deferred): localhost warning misses [::1]; check_git list-error branch untested
- Task 26: minor (deferred): env_file passes POSTGRES_PASSWORD/COMPOSE_PROFILES into adus container; interactive prompt + cold build untested
- Task 26: minor (deferred): README !override snippet needs Compose 2.24+; empty compose --short passes check silently
- Task 27: minor (deferred): release.yml applies latest to pre-release tags (drop type=raw latest, rely on flavor latest=auto); release doesn't gate on CI; arm64 via qemu slow (web stage --platform=$BUILDPLATFORM, timeout-minutes)

## Follow-up plan
- Task 1: minor (deferred): reviews API repository.name now carries display name (misleading field name)
- Task 2: minor (deferred): ~~unused name field in repositories page Repo type~~ (resolved in post-implementation tidy-up); no 'N selected' hint for hidden selections
- Task 3: minor (deferred): GlobSet build failure mapped to InvalidGlob(message); settings replace read-then-write not transactional
- Task 4: minor (deferred): TooLong/TooMany pattern + >500 keywords + [] keywords branches untested; settings PUT read-then-write race
- Task 6: minor (deferred): confirm action no busy guard; keywords not validated client-side
- Task 7: minor (deferred): fail_stale inside select arm stalls promote during DB outage
- fail_stale SQL string is one long line (cosmetic)

## Agentic review engine (plan 2026-11-21)
Task numbers below are this plan's tasks. Sources: the per-task reviews, final review #1 (Tasks 1–10, 12) and final review #2 (Tasks 11, 13–15); items those reviews or the fix waves resolved are left out.
- Task 1: minor (deferred): `@adudu review generalist` not run through `handle_comment` in a test
- Task 2: minor (deferred): merge loop duplicated in `anthropic.rs`/`gemini.rs`, tool-declaration mapping ×3; `error_text` ignores a top-level `message`/`detail` string (vLLM-style errors), so only overflow detection would gain — add with a vLLM fixture
- Task 2: minor (deferred): OpenAI/Gemini still send an empty system message when `system` is empty (only `test_key`)
- Task 3: minor (deferred): `git-remote-https` can outlive git on clone timeout (kill the process group/job object); failed workspace removals wait for the restart sweep (add the sweep to `run_scheduler`); no tests for ADS `:stream`, trailing-dot secret names, short names; split `workspace.rs` (path half to its own file)
- Task 3: minor (deferred): document that the clone-root guarantee assumes a sticky / not other-writable parent (shared non-sticky `TMPDIR` is not covered) and that uid-mapping filesystems (bind/FUSE) fail closed into diff-only
- Task 3: minor (deferred, live check): Azure git clone URL with the project GUID not verified against a real organisation (a failure only degrades to diff-only)
- Task 4: minor (deferred): ~~split `tools.rs` (defs / search)~~ (resolved in the review crate cleanup); move `read_text` beside `RepoWorkspace`; excerpt marker " [line truncated]" also used for non-line cuts; `grep_file` builds full vectors per file (bounded); one uncancellable `is_match` on a 64 KiB line can still run 6–16 s past the budget (tune the window with numbers); `find_files` prints "No files match" plus the time note when cut before any match; Io message not asserted in tests
- Task 5: minor (deferred): overflow retry resends an identical request when `compact_for_overflow` changed nothing (one extra 400); tool-def Vec cloned each step (`READ_ONLY_DEFS` is now a `LazyLock` and `offered_tools` was inlined), `message_char_len` re-serializes arguments each step; test gaps: `ToolsUnsupported` on the overflow retry, NoTools + emitted tool calls, real concurrency of buffered tools
- Task 5: minor (deferred, live check): providers' acceptance of the wrap-up history (read-only tool calls in history while only the submit tool is offered) on Anthropic and Gemini
- Task 6: minor (deferred): neutralization test never injects `</rules>` into a rule; `skip_note` (pre-Finder manifest reasons) and `skip_reason_label` (summary reasons) use string literals rather than a closed `SkipReason` enum; repo instructions alone never trigger the Rules specialist in Specialists mode (needs a spec change, spec §4.7)
- Task 7: minor (deferred): ~~`read_file_snippet` hand-builds a partial `Toolbox` (free fn over the `Arc`s)~~ (resolved in post-implementation tidy-up); test gaps: cap boundary Critical vs Warning, a second in-flight `ToolsUnsupported`, Rules exemption prompt text; ~~flaky `discover_models` server test on shared Redis~~ (consolidated into `discover_models_never_sends_a_stored_key_to_a_new_base_url` and `discover_models_caches_per_key_and_supports_refresh`)
- Task 8: minor (deferred): ~~move `collect_candidates`/`all_failed`/`finder_cache_tokens` from `engine.rs` to `finder.rs`~~ (resolved; now `finder/outcome.rs`); test gaps: dedup deadline, `truncated_by_cap` note, `ToolsUnsupported` discarding a sibling success, git 2.30 Warn; `FakeChat` in-flight count leaks on a deadline cut
- Task 8: minor (deferred, live check): Docker image git runtime and `GitCliCloner` end to end against a real provider
- Task 9: minor (deferred): no test for PUT `/settings` with `review_mode: null`; test helper `unwrap`; Indonesian doc comments
- Task 10: minor (deferred): `ReviewMode` TS type defined in two pages (move to a shared `#lib` type); no in-flight guard on the review-mode Select
- Task 11: minor (deferred): a tiny follow-up push to a large PR counts as small (add one sentence to spec §4.13 or decide); settings helper text says "one Generalist pass" while it is one call per batch; settings skeleton lacks the helper-text lines (small layout jump)
- Task 12: minor (deferred): refactor the duplicated diff walkers (fix-wave C-7; `small_pr::changed_lines` was unified with `prompt::changed_line_counts` in the post-implementation tidy-up); the Verifier context starts ~40 lines before `start_line` with a 200-line / 8,000-char read cap, so on a very long span the finding's own line may fall outside it (the tool-enabled Verifier can still read it)
- Task 13: minor (deferred): no Verifier-deadline wiring test, no nudge-after-time-wrap-up test, no NoTools time wrap-up test
- Task 13: minor (deferred): reclaim after 35 min slows dead-worker takeover. Idea: the running worker refreshes its entry's idle time on each heartbeat (XCLAIM … JUSTID to itself), so RECLAIM_IDLE can go back to short.
- Task 13: minor (deferred): `LOCK_TTL` = `RECLAIM_IDLE` = 35 min; after a crash, a reclaim at exactly 35 min may still find the lock held for milliseconds, which costs one 30 s lock-busy retry (attempt unchanged, no double processing)
- Task 14: minor (deferred): `deduplicate_findings` takes `Option<&TokenBudget>` while the others take `Option<&Arc<TokenBudget>>` (in the post-implementation tidy-up `verifier::verify_diff_only` and `dedup::deduplicate_findings` share `agent::chat_low_effort` taking `Option<&TokenBudget>`); settings label "(0-100000000)" is hard to read
- Task 14: minor (deferred): the token ceiling is per run, so a Generalist review retried for `AllKeysFailed` (up to `MAX_ATTEMPTS`) may spend up to the ceiling on each attempt
- Task 14: minor (deferred): ~~the usage page types `cache_write_tokens` but does not show it (trim the type or add a column)~~ (resolved in post-implementation tidy-up: trimmed from `Daily` and `Row` types in `web/src/routes/usage/+page.svelte`)
- Task 15: minor (deferred): plan-mandated false positives (`x-api-secret` header, i18n keys like `forgot_password_hint`); false negatives: typed declarations (`password: str = "…"`), escaped quotes, YAML/compose unquoted (`POSTGRES_PASSWORD: value`)
- Task 15: minor (deferred): grep's 500-char cut runs before redaction and can show a partial token; a one-line double PEM masks only the first; the redacted-output counter double-counts on a concurrent cache miss (debug only); engine redaction runs on the async thread (tiny bodies)
- Task 15: minor (deferred): accepted trade-offs of the narrowed rules: `.env` values ending in `,`/`)` or containing `(` are not masked; indented env lines (YAML `- POSTGRES_PASSWORD=…`) are not masked; one base64-looking word after a quoted BEGIN is still masked
- Final review #1: minor (deferred): `RepoWorkspace` drops its `TempDir` on an async worker thread (hand `remove_dir_all` to `spawn_blocking`); the PR manifest is uncapped and repeated in every batch/step (`compact` never shrinks `messages[0]`); no summary note when `clone_spec` is `None` (e.g. Azure repo without a project GUID); repository instructions are read from the PR head (consider the base commit); watch `verifier_dropped` before tuning `VERIFY_CONCURRENCY`
- Final review #1 / fix-wave re-review: minor (deferred): `workspace.rs` doc comment not rewrapped
- Provider models (merged plan): minor (deferred): bare `"thinking"` marker triggers the no-effort retry too broadly (narrow it, add a negative test); every call to a non-reasoning model costs one rejected request first (no per-model memory); `provider_error` echoes provider text (≤ 200 chars, never the key or URL) and a decrypt error maps to 502; provider + key create not atomic; edit dialog needs a live test; one failed request blanks the Repositories page; test gaps

## PR discussion awareness & learning (plan 2026-11-23)

- Azure thread links: `PrThread.url` is always `None` on Azure, so learned memories have no "View thread" link (needs the repo web URL to build one)
- Engine deadline tests in `crates/review/tests/engine.rs` flake under full-workspace `-j 2` load (pass solo); widen their margins
- Learned-memory inserts and the `pr_learning_runs` row are not one transaction: a DB failure between them can duplicate up to 5 memories on retry
- Semantic Dedup's `already_raised` citation is not checked against the finding's file (only the prompt-level data guard stops an injected thread from suppressing an unrelated finding)
- Memory prompt injection has no cap or relevance selection, so prompts grow with the number of active memories

## Anthropic safety-classifier refusals (2026-11-27, live run on better-booru PR #15)

- Resolved 2026-11-27 (Finder field renamed to `review_log`, worded as a work record; confirmed by live Sonnet 5.5 runs on PR #18 and #20, no refusal): Sonnet 5.5 declines the first Finder request with `stop_reason: "refusal"`, `category reasoning_extraction`. The likely trigger is the Finder prompt asking the model to write out its reasoning: the required, first-listed `submit_findings.reasoning` field, "Write \"reasoning\" first ... why each suspicion was reported or dismissed" (`prompt.rs` FINDER_OUTPUT_TOOLS, workflow step 4) and "they record your reasoning" (FINDER_DISMISSED_TOOLS). Server-side `fallbacks: "default"` never retries this category. Options: rename the field to a work log that never asks for reasoning (keeps prose recovery), or drop it and rely on summarized thinking; either changes the Task 3 decision, so update the change spec and SPEC.md. A refusal is `Invalid`, so the whole job goes dead on one Finder refusal.
- Uncommitted with this note: `anthropic.rs` reports refusals as `request declined (stop_reason refusal, category …)`, discards output before a `fallback` block, and opts Sonnet 5.5+/Opus 5+/Fable into `fallbacks: "default"` (SPEC.md §8.4 updated).

## Finder recall on Claude Sonnet 5.5 (2026-11-27, live runs on better-booru PR #18 and #20)

Cause unknown: harness or model. Kodus has not been run on Sonnet 5.5 here, so there is no baseline; run Kodus on the same PR with Sonnet 5.5 before changing Adus for it.

- Sonnet's first Finder pass stops after 4 to 6 of its steps with zero or one candidate (PR #20: two read rounds, one grep round, submit); the coverage gate lets it through because every changed file was read. The Synthesis Rescue pass adds one finding. PR #20 covered 2 of Kodus's 4 PR #14 problems (`posts.go:165`, the migration hash leak); DeepSeek on the same prompts (PR #21) covered all 4.
- It overrides the Finder's dismissal rules in its own thinking: its review log calls the S3 `Exists` error read as a miss "acceptable" because the caller regenerates (PR #20), and the discarded `_, _ =` update errors "only affect orphan bookkeeping" (PR #18); both are excuses the prompt forbids.
- It never fills `dismissed` (`dismissed=0` in every pass); dismissals go into `review_log` only, so the per-dismissal debug lines are missing.
- Levers to try once a baseline exists: Finder effort `xhigh` for Sonnet 5.5 (Anthropic recalibrated its effort levels and recommends `xhigh` for agentic coding); a required `dismissed` entry per suspicion in the forbidden-excuse categories (beyond Kodus, which has no `dismissed` list).

## Verifier refutes on "the caller copes" (2026-11-27, DeepSeek run on PR #21)

- The Verifier refuted `cache.go:124` (transient S3 `Exists` error read as a cache miss) with "the error-swallow is real, but the described harm is refuted … returning the error would fall into the exact same regeneration". That is the "a caller recovers" argument the Finder may no longer use for dismissals; the Verifier's "None of these refutes a finding" list has no such clause. Option: add that a caller coping with the outcome afterwards does not refute a hidden error, an error read as a miss, or a skipped fallback. Kodus's Verifier has no such clause either, so check its behaviour on the same finding first.

## Sharded Rules (plan 2026-11-25-review-engine-sharded-rules, final review 2026-11-27)

- Rule evidence has no per-review cap on candidates: the Finder deadline and the token budget bound it, but a broad rule over a large PR can still start many collectors before the budget runs out.
- Evidence loops start only after every shard finishes (`run_sharded_rules` collects shards before the evidence stream); pipelining would overlap them.
- `TokenBudget::wrap_ups()` (read as `finder_wrap_ups` for the summary) now also counts budget-driven rule-collector wrap-ups; a separate counter would keep the Finder note exact.
- On a `ToolsUnsupported` Finder re-run, every shard and collector (started or not) still runs and its findings are discarded (wasted calls); the diff-only re-run checks `<rules>`. Stopping rule work once the Finder reports `ToolsUnsupported` would save the calls.
- Verified rule findings are lost when every Finder task fails (the review fails and is retried, as with the old Rules specialist).
- `capped_excerpts` keeps the original `[path: lines X-Y of Z]` header on a truncated excerpt and drops later small excerpts after the first one that crosses the 24,000-char cap.
- `rules_evidence.rs` `first_object` / `loose_submission` are a third copy of the scan-and-deserialize loop (`parse::first_json_object`, the Verifier's `loose_verdict`); share one helper in `parse.rs`.
- Tests: no case for collector error / unparseable submission / `no_excerpts` / unparseable judge (fail-closed branches); the shard parser's invalid-entries block never mixes in a valid item; no test pins diff-unredacted vs `<file_content>`-redacted; `evidence_judge_rejects_violated_verdict_without_excerpt_line` actually tests `read_contains_line`; `run_sharded_rules_evaluates_matching_files_and_skips_unmatched` repeats body/severity/model asserts the engine test pins; the tool-less-fast-model case asserts `1..=4` collector calls (proves only that the fifth loop is skipped).
- The sharded-rules parallelism engine test relies on a 300 ms hold of the Finder; watch it for flakes on a loaded CI runner.
- No test pins that the Verifier starts before slow rule work finishes (the parallelism test proves only rules-during-Finder concurrency): delay the `RuleEvidenceJudge` stage and assert the Verifier call comes first.
- Rule-collector wrap-ups after the Finder finishes are not counted in `finder_wrap_ups`, and `budget_skipped` counts only rule work that never started, so a collector cut by the budget mid-run is not named in the summary warning.
- `read_file` formats each row number twice (`prefix` for the budget check, then `push_numbered_row`).
- Small polish: the shard rule formatter (`[n] (sev) title`) lacks a comment on why it does not reuse `prompt::format_rules`; rule body ends with two parentheticals in a row when `cited_line` is set; `body.push_str(&format!(..))` allocates twice; the first collector that hits `ToolsUnsupported` logs the variant name rather than a reason string; SPEC's fail-closed item does not list the skipped-start reasons (`token_budget`, `no_time_left`, `tools_unsupported`), which the evidence-loop bullet does; `queue_key` keeps an unreachable `ShardedRules` arm for exhaustiveness.

## Thread conversations & curated learning (plan 2026-11-27)

- `web/src/lib/components/memory-dialog.svelte`: edit-and-approve makes 2 sequential requests (`PATCH` then `POST /approve`)
- Azure thread-id parser (`webhooks.rs`, `_links.threads.href`) trailing-slash/query hardening + reply detection `id > 1`
- Azure `PATCH` status camelCase vs numeric `CommentThreadStatus` verification against a live Azure PR
- `crates/review/tests/threads.rs`: missing test for 20-comment prompt cap / `shown_index`
- `review_threads` fixed via human-status sync have `fix_sha = None`
- GitHub `fullDatabaseId` may be absent on older GitHub Enterprise Server

## Requirements context (plan 2026-12-02-requirements-context, final review 2026-12-02)

- `quote_found` has no minimum quote length: a one-word real quote can back a requirements-based drop (harden with a minimum length or word count)
- `text.rs` `extract_urls`: a bare URL directly followed by an entity (`&nbsp;`, `&quot;`) now decodes the entity into the URL, so that PRD 404s and is skipped (decode first, then cut at whitespace/quote)
- Version rule uses only the reviewed files as `changed_paths`: a PRD the PR changes but that is ignored, over the file limit or too large is read at the old version (pass all PR changed paths)
- GitHub blob links with `/` in the branch name are split at the first segment (ref ambiguity; 404 then skip)
- `quote_found` re-normalizes up to ~2 MB of requirement text per quoted drop; `redact_secrets` over the fetched docs runs inline (store normalized texts once, move redaction to `spawn_blocking`)
- The brief call still runs when the review ends with no candidates (cancelled, never cached; cost only)
- Azure: empty `path=` requests the repo root; the whole PRD is downloaded before the 200K cut; `git_url` `None` skip is not logged; no test for a 403 or parent-batch auth error; version rule compares repo name only; project-less `/{org}/_git/{repo}` and `DefaultCollection` links unsupported
- GitHub: `http` blob links accepted (harmless, never requested); `closingIssuesReferences(first: 10)` literal not tied to `MAX_LINKED`; `Accept: application/vnd.github.raw` vs documented `raw+json`; partial-data handling and the `FORBIDDEN` warn not checked against live GitHub (the warn has no automated test)
- `text.rs`: `HREF=` / `href = "…"` not matched; `<li><div>x</div></li>` renders `-\nx`; `script`/`style` bodies kept; `td`/`th` joined without a separator; few unit cases (numeric entity, multibyte)
- Verifier: dropped-quote count is a `debug!` log, not a `trace.rs` event; the system prompt never names `search_requirements` (check usage in a live trace); a stray U+001E in untrusted PR text moves the cache split (cache hit rate only); long unwrapped rustdoc on `build_user_prompt`; ~~`review_stages` has 8 parameters~~ (resolved)
- Tests/hygiene: `brief_key_changes_with_input_and_version` never changes the version; DB settings round-trip uses the default `requirements_context = true`; `test_support::msg_text` returns only the first part; `gemini::wire_contents` is `pub(crate)` only for an OpenAI test
- Web: Settings switch help text lacks `aria-describedby`

## Azure thread reply fixes (plan 2026-12-08-azure-thread-reply-fixes, final review 2026-12-08)

- `learn.rs` curator prompt: for a thread Adus closed as by design, Azure `status` is now `"wontFix"` next to `adus_finding.outcome: "by_design"`; omit `status` when `thread.adus` is present, or state that the Adus outcome wins
- Worker: a busy `PrComment` / `ThreadReply` logs `pr_busy` at info and re-queues every 5 s (about 360 times during a 30 min review); drop to `debug` for comment jobs if logs get noisy. An API reply in a human thread now costs one `get_thread` call in `help_reply`
- Not verified against live Azure: whether comment edits fire `ms.vss-code.git-pullrequest-comment-event` (an edited `@adudu <unknown>` reply in a human thread would get the help text again, as UI replies already did)

## Pricing sheet virtual list (plan 2026-12-08-pricing-sheet-virtual-list, review 2026-12-08)

- Closing and reopening the Model pricing sheet restores the last scroll position (segment and query also survive); reset `scrollOffset` on open if that should start at the top
- One extra render per filter change: the template renders the old virtual items once before the effect passes the new count (about 30 rows, harmless)

## Review crate cleanup (plan 2026-12-23-review-crate-cleanup)

- **Likely bug:** in push validation (`threads/validate.rs`), when `set_thread_status` fails for a confirmed fix, or the model's answer is not valid JSON, the thread is still marked validated at the new head. It stays open until its file changes again. Kept as it was during the refactor; fix it with a test
- `tests/threads.rs` has no push-validation case for a missing thread, an unreadable thread, a non-retryable LLM error, invalid JSON or a failed status update
- `clone_is_bounded_by_the_finder_deadline` gives the whole review 450 ms and fails when other test programs run beside it (passes alone); widen it with the other deadline tests
- Outside the crate, from the survey: split `crates/server/src/pricing.rs` (rates / sync); one range-check helper in `api/settings.rs`; split `chat_once` in each LLM client; drop the test-only `usage::daily` / `usage::breakdown`; share `ACTIVE_REPO` between `memories.rs` and `rules.rs`

# Concise PR Comments and Closed Informational Threads Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Adus comments short, impact-first and readable, and stop Adus's informational Azure threads from blocking merges.

**Architecture:** There is no new stage. Writing rules go into the existing Finder `body` instructions, the Enricher title instruction and the thread-reply prompts; the verified body is still never rewritten. On Azure, `thread_body` takes a status: finding threads stay active (`1`), while the summary thread and every `post_comment` thread are created closed (`4`).

**Tech Stack:** Rust workspace (`adus-git`, `adus-review`), wiremock tests, `#[test]` prompt tests.

**Spec:** `docs/superpowers/specs/2026-12-01-concise-comments-and-closed-info-threads-design.md`

## Global Constraints

- Clean-room and no-assumption rule (AGENTS.md, binding, carried verbatim into every subagent prompt):
  1. Kodus community code (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. Kodus enterprise code (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. Order of authority: the task brief (or active unmerged change spec), then docs/SPEC.md (and DESIGN.md for `web/`), then AGENTS.md and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. Openness: every implementer report lists its assumptions under an "Assumptions" heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. Reviewers flag as Important any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing docs/SPEC.md updates when SDD completes.
  5. Plans and prompts: every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.
- The writing rules are Adus's own wording, distilled from `softaworks/agent-toolkit` `writing-clearly-and-concisely` (MIT). Never paste the skill's files.
- No Finder prompt or tool schema may contain the word "reasoning" (an existing prompt test enforces it).
- The Finder `<ReviewInstructions>` prefix stays byte-identical across `SpecialistKind`s.
- Enricher still never rewrites `body`.
- GitHub provider code is unchanged.
- Azure thread status values: active = `1`, closed = `4`.
- Build: `-j 6` (fall back to `-j 4` on `os error 1455`). Run only the touched crates' tests, plus `cargo clippy --workspace --all-targets -j 6 -- -D warnings` and `cargo fmt --all` before each commit.
- Commits: Conventional Commits ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Commit on the feature branch only; never push.

## Review Focus

1. **Finding threads stay active on Azure.** An inline finding thread created closed would hide real findings. Pinned by the existing `"status": 1` assertion on `threads[0]` in `post_review_thread_context_has_leading_slash`, which Task 1 keeps.
2. **A precedent block still reads well after `**Fix:**`.** `apply_precedent` appends `\n\n**Precedent:** ...` after the body, so the body's last paragraph is `**Fix:**` and the Precedent comes after it. No code change; the existing precedent tests stay green.
3. **Diff-only Finder prompt gets the same rules.** The `with_tools = false` variant must not miss them. Pinned by Task 2's test, which loops over both variants.
4. **Thread reply on a "fixed" push validation is one sentence.** Covered by prompt text only; there is no runtime check. Reviewers read the final `VALIDATE_SYSTEM`.
5. **Human-status sync is unaffected.** `human_outcome` (`threads.rs:737`) maps `"closed"` to Fixed only for `review_threads` rows (finding threads). Summary threads never get a row, so a closed summary is never read as a fixed finding. No change needed; reviewers confirm no new caller reads summary threads by status.

---

### Task 1: Azure informational threads created closed

**Files:**
- Modify: `crates/git/src/azure.rs:271-280` (`thread_body`), `:728-773` (`post_review`), `:824-833` (`post_comment`)
- Test: `crates/git/tests/azure.rs:633-636` (summary assertion), `:713` (`post_comment_posts_thread_without_context`)

**Interfaces:**
- Produces: `fn thread_body(content: &str, context: Option<Value>, status: i64) -> Value`, plus private consts `THREAD_ACTIVE: i64 = 1` and `THREAD_CLOSED: i64 = 4` in `azure.rs`.

- [ ] **Step 1: Update the two tests to expect closed**
  - In `post_review_thread_context_has_leading_slash`, the summary assertion becomes `json!({ "comments": [{ "content": "summary", "commentType": 1 }], "status": 4 })`. Change the comment above it to say the summary is a closed thread without `threadContext`.
  - In `post_comment_posts_thread_without_context`, the `body_json` matcher becomes `json!({ "comments": [{ "content": "hi", "commentType": 1 }], "status": 4 })`.
  - The `threads[0]` (inline) assertion keeps `"status": 1`.
- [ ] **Step 2: Run and see them fail**
  - Run: `cargo test -p adus-git -j 6 --test azure post_`
  - Expected: FAIL. The summary has `status` 1, and the `post_comment` mock gets no matching request.
- [ ] **Step 3: Implement**
  - `thread_body` writes the given `status`.
  - The inline threads in `post_review` pass `THREAD_ACTIVE`.
  - The summary thread in `post_review` and the thread in `post_comment` pass `THREAD_CLOSED`.
  - Update the doc comments of `post_review` and `post_comment`: informational threads are created closed so the Azure "all comments resolved" policy does not block merges.
- [ ] **Step 4: Run and see them pass**
  - Run: `cargo test -p adus-git -j 6 --test azure`
  - Expected: all PASS.
- [ ] **Step 5: Commit**
  - Message: `fix(git): create Azure summary and reply threads closed`

### Task 2: Writing rules in the Finder, Enricher and thread prompts

**Files:**
- Modify: `crates/review/src/prompt.rs:252` (`finder_fields` `body` line)
- Modify: `crates/review/src/parse.rs:287` (`submit_findings` schema `body` description)
- Modify: `crates/review/src/enrich.rs:41` (`ENRICH_SYSTEM` `title` line)
- Modify: `crates/review/src/threads.rs:55` (`VALIDATE_SYSTEM` `fixed` verdict) and `:74` (`REPLY_SYSTEM` `reply` paragraph)
- Test: `crates/review/src/prompt.rs` tests module (one new test)

**Interfaces:**
- Consumes: nothing from Task 1.
- Produces: prompt text only. No signatures change.

- [ ] **Step 1: Write the failing test** in `prompt.rs` tests:

```rust
#[test]
fn finder_body_rules_reach_every_finder_variant() {
    for kind in [SpecialistKind::Generalist, SpecialistKind::Bug, SpecialistKind::Security, SpecialistKind::Performance] {
        for with_tools in [true, false] {
            let p = build_finder_system_prompt(kind, with_tools);
            assert!(p.contains("**Fix:**"), "{kind:?} {with_tools}");
            assert!(p.contains("under 100 words"), "{kind:?} {with_tools}");
        }
    }
}
```

  Use the real `SpecialistKind` variant names from the code if they differ.
- [ ] **Step 2: Run and see it fail**
  - Run: `cargo test -p adus-review -j 6 --lib finder_body_rules`
  - Expected: FAIL on the `**Fix:**` assertion.
- [ ] **Step 3: Replace the Finder `body` field line** in `finder_fields` with this exact text (indent the sub-items two spaces under the field):

```text
- "body": the finding, written for the developer who reads it in the pull request. It is posted as written, so:
  - First sentence: what breaks, for whom, and when. A reader must be able to act on that sentence alone.
  - Then the cause: at most 2-3 sentences naming the symbols, files and line numbers through which it fails.
  - Last, in its own paragraph: "**Fix:** " and exactly one recommendation, with no "or" alternatives.
  - Use active voice, positive statements and concrete words ("returns null", not "an issue may occur"). State each fact once.
  - No filler or hype words (crucial, robust, seamless, leverage, ensure, "it's important to note"), no hedging, no emoji, and no bold except the "**Fix:**" label.
  - Aim for under 100 words; go longer only when the code path needs it.
```

- [ ] **Step 4: Update the other prompts**
  - **`parse.rs:287` `body` description:** `"What breaks and when (first sentence), then the cause path (symbols, files, line numbers), then \"**Fix:**\" with one recommendation. Under 100 words when possible. Posted as written."`
  - **`enrich.rs:41` `title` line:** `"title": one line, at most 100 characters, that names the symptom the body's first sentence states (what breaks), not the internal mechanism. Add nothing the body does not say: no other cause, impact or fix.`
  - **`threads.rs:55` (`VALIDATE_SYSTEM`):** the `fixed` verdict ends with `and a one-sentence confirmation naming what fixed it in "reply".` This replaces `a short, polite confirmation`.
  - **`threads.rs:74` (`REPLY_SYSTEM`):** the `reply` paragraph becomes `"reply" is a short markdown answer to the comment the request names, addressed to its author. Lead with your conclusion in one sentence, then at most 2 sentences on what you checked or what is left. Use active voice and concrete words; no filler, no hedging, no emoji. Do not repeat the finding and never quote secrets.`
- [ ] **Step 5: Run the crate's tests**
  - Run: `cargo test -p adus-review -j 6 --lib`. Expected: PASS, including the existing no-"reasoning" and byte-identical-prefix tests.
  - Run: `cargo test -p adus-review -j 6 --test engine`. Expected: PASS. The 4 known-flaky deadline tests may need a solo rerun.
- [ ] **Step 6: Commit**
  - Message: `feat(review): impact-first concise writing rules for findings and replies`

### Task 3: Sync docs/SPEC.md and mark the spec implemented

**Files:**
- Modify: `docs/SPEC.md`:
  - line ~288, the `findings` item `body` text: becomes "impact-first sentence, cause path, then `**Fix:**` with one recommendation, under ~100 words; posted as written after verification";
  - the Azure provider bullet (~line 143-147): add "summary and `post_comment` threads are created `closed` (status 4) so 'all comments resolved' branch policies do not block merges; finding threads are created `active`";
  - §8.6: reply style is conclusion first, at most 2 more sentences;
  - §10: add an entry for this change spec.
- Modify: `docs/superpowers/specs/2026-12-01-concise-comments-and-closed-info-threads-design.md`: `Status: approved` becomes `Status: implemented`.
- `docs/ARCHITECTURE.md`: no change. No stage, seam or timeout changes.

- [ ] **Step 1: Edit the docs as listed**
- [ ] **Step 2: Verify:** `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -j 6 -- -D warnings` are both clean.
- [ ] **Step 3: Commit** with message `docs: sync SPEC for concise comments and closed info threads`.

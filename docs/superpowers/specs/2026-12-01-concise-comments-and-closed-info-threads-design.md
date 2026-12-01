# Concise PR comments and closed informational threads

Date: 2026-12-01 · Status: implemented · Size: small change

## Intent

1. **Readable comments.** Adus comments must be short, dense and clear for the people reading the PR. Today a finding body is often one ~280-word paragraph: the mechanism comes first, the impact is buried in the middle, and the fix offers alternatives ("... or fall back to ...").
2. **No merge blocking by informational comments.** Azure DevOps branch policy "all comments must be resolved" blocks the merge until every active thread is closed. Each review (every push included) posts an active summary thread that someone must close by hand, even when no issue was found.

## Goals

- A finding reads in this order: impact (first sentence), cause path (2–3 sentences with symbols and line numbers), `**Fix:**` with one recommendation.
- Titles name the symptom, not the internal mechanism.
- Thread replies are short and lead with the answer.
- On Azure, every Adus comment that is not a finding is created already closed.

## Non-goals

- No new LLM stage. The verified `body` is still never rewritten after the Verifier (`enrich.rs` invariant stays).
- No GitHub change. GitHub's "Require conversation resolution" only counts inline review threads. The summary (a `COMMENT` review body) and issue comments have no resolve state and never block merges.
- No `APPROVE` review on GitHub when nothing is found. The PAT is personal, so it would approve as that person and count as a required review.
- No hiding or minimizing of older summaries (noise only, not merge-blocking; add later if PRs feel cluttered).
- No change to the deterministic summary text or the static command, HELP or no-model texts. They are already short.
- No comment language setting. Comments stay in English.

## Anti-goals

- A shorter body that drops the trigger or the code path, so the developer can no longer verify the finding.
- Closing a finding thread. Finding threads stay active until the existing fix-validation flow, or a person, changes them.

## Approaches

- **A. Condensed writing rules in the existing prompts (chosen).** Adus-worded rules distilled from `softaworks/agent-toolkit` `writing-clearly-and-concisely` (MIT): Strunk's composition rules plus its AI-writing signs, and a bottom-line-up-front order. They are added to the Finder `body` field, the Enricher title and the thread reply prompts. Cheap; the body is written once and still verified. The risk is that models sometimes still ramble.
- **B. A post-Verifier copyedit stage.** It produces the most consistent output, but it rewrites verified text (claims nobody checked) and adds one LLM call per finding. Kept as a follow-up if A is not enough.
- **C. Paste the skill files into the prompts.** Rejected: tens of thousands of characters on every Finder call, mostly irrelevant to code comments.

## Design

### 1. Writing rules (prompt text, Adus's own wording)

Shared rules, kept to about 10 lines:

- First sentence: what breaks, for whom and when. A reader must be able to act on it alone.
- Then the cause path: at most 2–3 sentences naming symbols, files and line numbers.
- End with `**Fix:**` and exactly one recommendation, with no "or" alternatives.
- Use active voice, positive form and concrete words ("returns null", not "an issue may occur").
- Say each fact once. No restating, no "the same happens when..." unless it is a distinct trigger.
- No filler or AI-style words (crucial, robust, seamless, leverage, ensure, it's important to note), no hedging, no emoji, no bold except the `**Fix:**` label.
- Target under ~100 words. Go longer only when the code path needs it.

Where the rules go:

- **Finder `body` field** (`prompt.rs` `finder_fields`): replaces the current "trigger, impact, code path, then fix" line with the order and rules above. It stays inside the shared `<ReviewInstructions>` prefix, byte-identical for every specialist.
- **Enricher title** (`enrich.rs` `ENRICH_SYSTEM`): the title names the symptom the body's first sentence states, at most 100 characters, and still adds nothing the body does not say.
- **Thread replies** (`threads.rs` `REPLY_SYSTEM` and the push-validation `reply`): lead with the verdict in one sentence, then at most 2 sentences of what was checked or what is left.

### 2. Azure: informational threads created closed

- `thread_body` takes a status. Inline finding threads keep `1` (active). The summary thread in `post_review` and every `post_comment` thread (command replies, HELP, no-model message) use `4` (closed).
- GitHub is unchanged.

## Constraints

- Clean-room rule (AGENTS.md) applies; the skill is MIT and its rules are restated in Adus's own words, not copied.
- The Finder prompt prefix must stay byte-identical across specialists (provider caching).
- The final task syncs `docs/SPEC.md` (finding format, Azure thread status) and marks this spec implemented.

## Left to the builder

- Exact prompt wording within the rules above.
- Test updates: Azure tests asserting `status: 1` on summary and `post_comment` threads; prompt snapshot or contains-assertions if any exist.
- Whether any code reads Adus summary threads by status (dedup, learning, `list_pr_threads`) and needs to accept closed ones. It is expected not to, since Adus comments are filtered by marker.

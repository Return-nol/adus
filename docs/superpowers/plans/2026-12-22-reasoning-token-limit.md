# Reasoning Token Limit Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let admins set the reasoning token limit (Default / Custom / Unlimited) in Settings › Limits & Budgets, and retry a reasoning-exhausted LLM call once without reasoning.

**Architecture:** A nullable `settings.reasoning_max_tokens` column. `LlmRouter` reads it per call into a new `ChatRequest.reasoning_limit`, and each client turns it into its wire cap. The shared `chat_with_effort_fallback` gains one more retry condition.

**Tech Stack:** Rust (sqlx, axum, wiremock), SvelteKit 5.

**Spec:** `docs/superpowers/specs/2026-12-22-reasoning-token-limit-design.md`

## Global Constraints

- Column `settings.reasoning_max_tokens integer NULL`, migration `migrations/0015_reasoning_max_tokens.sql`, `CHECK (reasoning_max_tokens IS NULL OR reasoning_max_tokens = 0 OR reasoning_max_tokens BETWEEN 1024 AND 200000)`. `NULL` = Default, `0` = Unlimited, `N` = Custom.
- Default reserves are unchanged: Low 4,096 · Medium 12,000 · High 23,000. Custom `N`: High = `N`, Low/Medium = `min(default, N)`.
- Unlimited:
  - OpenAI/compatible/OpenRouter: no max-tokens field.
  - Gemini: no `maxOutputTokens`, and `thinkingBudget: -1` (`thinkingLevel` models unchanged).
  - Anthropic: the Default reserve.
- Fallback: retry once with `effort = None` when the error is `LlmError::Invalid` whose message contains `exhausted max_tokens during reasoning`.
- API `PUT /api/v1/settings`, field `reasoning_max_tokens`:
  - absent = keep; `null` = Default; `0` = Unlimited; `1024..=200000` = Custom.
  - Anything else: `422 validation_error`.
  - `GET` returns `number | null`.
- UI copy:
  - Label "Reasoning token limit"; segments "Default / Custom / Unlimited"; NumberField unit "tokens", range 1,024–200,000.
  - Help text: "Extra output tokens a reasoning model may spend thinking, on top of its answer. Unlimited does not apply to Anthropic, which always needs a cap."
- Runtime SQL only (`query_as` + `FromRow`), `ApiError` / `ApiJson`, `#lib/...` imports, no `.unwrap()` outside tests. Cargo `-j 6`. Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never push.
- **Clean-room and no-assumption rule (verbatim from AGENTS.md):**
  1. **Kodus community code** (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. **Kodus enterprise code** (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. **Order of authority:** the task brief (or active unmerged change spec), then [docs/SPEC.md](docs/SPEC.md) (and [DESIGN.md](docs/DESIGN.md) for `web/`), then this file and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. **Openness:** every implementer report lists its assumptions under an `"Assumptions"` heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. **Reviewers** flag as **Important** any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing [docs/SPEC.md](docs/SPEC.md) updates when SDD completes.
  5. **Plans and prompts:** every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.

## Review Focus

- **The settings read fails** (DB blip) inside `LlmRouter::chat`: the call must proceed with `ReasoningLimit::Default`, not fail. Pin in Task 2.
- **The fallback retry also exhausts:** return that second error, with no third call. Pin in Task 2.
- **A Custom value below a lower effort's default** (e.g. `N = 2000`, effort Low): Low reserve is 2,000, not 4,096. Pin in Task 2.
- **A PUT that omits `reasoning_max_tokens`** (the existing Settings form before Task 4 lands, or other clients) must keep the stored value. Pin in Task 3.
- **The form switches Custom → Default → Custom:** the last number is kept in the form, and Save sends `null` while Default is selected. Covered by reading `toPayload` in Task 4.

---

### Task 1: Settings column

**Files:**
- Create: `migrations/0015_reasoning_max_tokens.sql`
- Modify: `crates/db/src/settings.rs` (`Settings`, `COLUMNS`, `update`)
- Test: `crates/db/tests/settings.rs`

**Interfaces:**
- Produces: `Settings.reasoning_max_tokens: Option<i32>`.

- [ ] **Step 1: Test** `reasoning_max_tokens_round_trips`: the default row is `None`; `update` with `Some(0)` then `Some(48_000)` then `None` round-trips each; `update` with `Some(500)` is `Err` (CHECK). Update every existing `Settings { .. }` literal in tests and code (`grep -rn "requirements_context:" crates`) with `reasoning_max_tokens: None`.
- [ ] **Step 2:** `cargo test -p adus-db -j 6 --test settings` must FAIL, because the column is missing.
- [ ] **Step 3:** Write the migration and the field. Bind the field as `$14` in `update`.
- [ ] **Step 4:** `cargo test -p adus-db -j 6 --test settings` must PASS.
- [ ] **Step 5:** Commit `feat(db): add settings.reasoning_max_tokens`.

### Task 2: Reasoning limit in LLM calls, plus the fallback

**Files:**
- Modify: `crates/llm/src/types.rs` (`ReasoningEffort::output_reserve`, `ChatRequest`, `chat_with_effort_fallback`)
- Modify: `crates/llm/src/openai.rs:156-157`, `crates/llm/src/gemini.rs:104-128`, `crates/llm/src/anthropic.rs:148-163`, `crates/llm/src/router.rs` (`chat`)
- Modify: `crates/llm/src/lib.rs` (re-export `ReasoningLimit`)
- Modify: the `ChatRequest { .. }` literals in `crates/review/src/agent.rs`, `crates/llm/tests/*.rs`, `crates/llm/src/openai.rs` (add `reasoning_limit: ReasoningLimit::Default`)
- Test: `crates/llm/tests/clients.rs`, `crates/llm/tests/router.rs`, unit tests in `types.rs`

**Interfaces:**
- Consumes: `Settings.reasoning_max_tokens` (Task 1).
- Produces:
  - `pub enum ReasoningLimit { #[default] Default, Unlimited, Max(u32) }` (`Debug, Clone, Copy, PartialEq, Eq, Default`).
  - `impl ReasoningLimit { pub fn from_setting(v: Option<i32>) -> Self }`: `None` → Default, `Some(0)` → Unlimited, `Some(n > 0)` → `Max(n as u32)`, negative → Default.
  - `ChatRequest.reasoning_limit: ReasoningLimit` (`ChatRequest::text` sets Default).
  - `ReasoningEffort::output_reserve(self, limit: ReasoningLimit) -> Option<u32>`: `None` only for Unlimited.

- [ ] **Step 1: Tests.**
  - Unit `output_reserve_follows_limit`:
    - High/Default = `Some(23_000)`; High/`Max(48_000)` = `Some(48_000)`.
    - Low/`Max(2_000)` = `Some(2_000)`; Medium/`Max(48_000)` = `Some(12_000)`.
    - any/Unlimited = `None`.
  - Unit `from_setting_maps_null_zero_and_number`.
  - `clients.rs`, OpenAI-compatible with effort High:
    - Unlimited body has no `max_tokens` key.
    - `Max(48_000)` body has `max_tokens == req.max_tokens + 48_000`.
  - `clients.rs`, Gemini (a non-`thinkingLevel` model) Unlimited: no `generationConfig.maxOutputTokens`, and `thinkingConfig.thinkingBudget == -1`.
  - `clients.rs`, Anthropic legacy-thinking model Unlimited: `max_tokens == req.max_tokens + 23_000`.
  - `clients.rs` `reasoning_exhausted_retries_without_reasoning`:
    - The first reply is `finish_reason: "length"` with reasoning only. The second reply is normal text.
    - Result is Ok. Exactly 2 requests, and the second has no `reasoning` / `reasoning_effort`.
    - Variant: both replies exhausted gives `Err(Invalid("…exhausted max_tokens during reasoning"))` after exactly 2 requests.
  - `router.rs` `router_applies_reasoning_setting`: set `reasoning_max_tokens = Some(0)` via `settings::update`; the fake client records `req.reasoning_limit == ReasoningLimit::Unlimited`. If the fake client does not record requests yet, extend it minimally.
- [ ] **Step 2:** `cargo test -p adus-llm -j 6` must FAIL to compile or FAIL, because the type is missing.
- [ ] **Step 3: Implement.**
  - **OpenAI:** set the cap field only when the reserve is `Some`, or when effort is `None` (`req.max_tokens` alone).
  - **Gemini:** for Unlimited, omit `maxOutputTokens` and send `thinkingBudget: -1`.
  - **Anthropic:** map Unlimited to `ReasoningLimit::Default` before computing the reserve.
  - **Router:** `settings::get(&self.db).await`, mapping an `Err` to Default with a `tracing::warn!`. Then `req.reasoning_limit = ReasoningLimit::from_setting(s.reasoning_max_tokens)`; `req` is owned, so make it `mut`.
  - **Fallback:** add `fn is_reasoning_exhausted(err) -> bool` (Invalid whose message contains `exhausted max_tokens during reasoning`) as a third condition in `chat_with_effort_fallback`.
- [ ] **Step 4:** `cargo test -p adus-llm -j 6` and `cargo test -p adus-review -j 6 --lib` must PASS.
- [ ] **Step 5:** Commit `feat(llm): configurable reasoning token limit and retry without reasoning when it runs out`.

### Task 3: Settings API

**Files:**
- Modify: `crates/server/src/api/settings.rs` (response struct ~line 45-80, body ~line 85-109, validation ~line 200-262)
- Test: `crates/server/tests/settings.rs`

**Interfaces:**
- Consumes: `Settings.reasoning_max_tokens` (Task 1).
- Produces: JSON `reasoning_max_tokens: number | null` on GET/PUT.

- [ ] **Step 1: Test** `reasoning_max_tokens_put_and_validate`:
  - GET is `null`.
  - PUT `{"reasoning_max_tokens": 48000}` returns 48000; then PUT `{}` keeps 48000.
  - PUT `0` gives 0; PUT `null` gives `null`.
  - PUT `500` and PUT `300000` give 422 `validation_error`.
- [ ] **Step 2:** `cargo test -p adus-server -j 6 --test settings reasoning` must FAIL.
- [ ] **Step 3: Implement.** The body field is `Option<Option<i32>>`, using the same deserialize pattern as `ignore_paths` (absent vs null). Validate `0 | 1024..=200000` with the message "reasoning_max_tokens must be 0 (unlimited) or between 1024 and 200000".
- [ ] **Step 4:** `cargo test -p adus-server -j 6 --test settings` must PASS.
- [ ] **Step 5:** Commit `feat(server): reasoning_max_tokens in the settings API`.

### Task 4: Settings UI

**Files:**
- Modify: `web/src/lib/components/settings/form.ts`, `web/src/lib/components/settings/limits-section.svelte`

**Interfaces:**
- Consumes: the API field (Task 3).

- [ ] **Step 1: `form.ts`.**
  - `Settings.reasoning_max_tokens: number | null`.
  - `SettingsForm` gains `reasoningMode: 'default' | 'custom' | 'unlimited'` and `reasoningMaxTokens: Num`.
  - Mapping from the server: `null` → default, `0` → unlimited, otherwise custom plus the number.
  - Payload: default → `null`, unlimited → `0`, custom → the number. The number is kept in the form while another mode is selected.
  - `validate`: for custom, require an integer in 1,024–200,000.
- [ ] **Step 2: `limits-section.svelte`.** Add the "Reasoning token limit" field, following the existing field pattern:
  - a `SegmentedControl` (Default / Custom / Unlimited) bound to `form.reasoningMode`;
  - a `NumberField` (unit "tokens") shown when the mode is custom, with `errors.reasoningMaxTokens`;
  - the help text from Global Constraints.
- [ ] **Step 3: Verify.**
  - `npx @sveltejs/mcp svelte-autofixer` on both Svelte files reports no issues.
  - `pnpm -C web check` reports 0 errors.
  - `pnpm -C web fmt:check` is clean, and `pnpm -C web build` succeeds.
- [ ] **Step 4:** Commit `feat(web): reasoning token limit in Settings › Limits & Budgets`.

### Task 5: Docs

- [ ] **Step 1: Update `docs/SPEC.md`.**
  - §2.1 and §3.1: migrations up to `0015`, plus the `settings.reasoning_max_tokens` column.
  - The Settings API section: the new field and its rules.
  - §6.1: the reserve table, the Custom/Unlimited rules per provider, and the reasoning-exhausted fallback.
  - §9 Settings page: the new field.
  - §10: a row for this spec.
- [ ] **Step 2: Update the other docs.**
  - `AGENTS.md` and `docs/ARCHITECTURE.md`: migrations `0001..0015`.
  - Mark the spec `Status: implemented`.
- [ ] **Step 3: Full verification.**
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -j 6 -- -D warnings`
  - `cargo test --workspace -j 6`: 0 failed.
- [ ] **Step 4:** Commit `docs: sync SPEC.md for the reasoning token limit`.

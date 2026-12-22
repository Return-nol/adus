# Reasoning token limit setting and reasoning-exhausted fallback

Date: 2026-12-22 · Status: implemented

## Why

A review of Azure PR #14440 died with `LLM: invalid request: empty response: model exhausted max_tokens during reasoning`. The model was DeepSeek v4.1 through OpenRouter. With effort High, the finder's cap is `MAX_OUTPUT_TOKENS` 8,192 plus the High reasoning reserve of 23,000. The model spent the whole cap thinking and wrote nothing. The requirements brief (fast model) failed the same way. `openai.rs` reports this as `LlmError::Invalid`, which the engine treats as fatal, so the job went straight to dead.

The reasoning reserve (`ReasoningEffort::output_reserve`: Low 4,096, Medium 12,000, High 23,000) is hard-coded, so an admin cannot give such a model more room.

## Goals

- Admins can set the reasoning token limit in Settings › **Limits & Budgets**: Default, a custom number, or Unlimited. No restart is needed.
- A call that still exhausts its cap while reasoning is retried once without reasoning instead of failing the review.

## Non-goals

- No per-provider or per-model setting. The setting is global.
- No change to the answer cap (`MAX_OUTPUT_TOKENS`, `BRIEF_MAX_TOKENS`, …) or to effort levels.
- No env var.

## Approaches

- **Global setting in Limits & Budgets (chosen by the user).** One value next to the other review limits.
- Per AI provider field. Narrower (only DeepSeek gets more room), but the user prefers the Settings section.
- Env var. Needs a restart and is not visible in the UI; rejected.

## Design

### Setting

- Migration `0015_reasoning_max_tokens.sql`: `settings.reasoning_max_tokens integer NULL`, `CHECK (reasoning_max_tokens IS NULL OR reasoning_max_tokens = 0 OR reasoning_max_tokens BETWEEN 1024 AND 200000)`.
  - `NULL` = **Default**: today's reserves.
  - `0` = **Unlimited**.
  - `N` = **Custom**: the reserve for effort High is `N`; Low and Medium keep their default reserve, capped at `N`.
- API `GET /api/v1/settings` returns `reasoning_max_tokens: number | null`. `PUT` accepts it as a three-state field: absent = keep, `null` = Default, `0` = Unlimited, `1024..=200000` = Custom. Any other value is `422 validation_error`.

### LLM calls (`crates/llm`)

- New `pub enum ReasoningLimit { Default, Unlimited, Max(u32) }` (`Default` is the default), carried on `ChatRequest` as `reasoning_limit`.
- `LlmRouter::chat` reads `settings::get` on each call and sets `req.reasoning_limit` from `reasoning_max_tokens` before calling the client. Review code is unchanged.
- The reserve for an effort becomes `Option<u32>` (`None` only when Unlimited):
  - **OpenAI / OpenAI-compatible / OpenRouter:** Unlimited sends no max-tokens field at all. Otherwise the field is `max_tokens + reserve`, as today.
  - **Gemini:** Unlimited sends no `maxOutputTokens`, and `thinkingBudget` is `-1` (dynamic). `thinkingLevel` models keep their level.
  - **Anthropic:** `max_tokens` is required, so Unlimited uses the Default reserve. A Custom value is used as is (`budget_tokens` and `max_tokens + reserve`).
- Each reasoning call is still bounded by `REASONING_REQUEST_TIMEOUT` (300 s) and the review deadlines.

### Fallback

- `chat_with_effort_fallback` (`crates/llm/src/types.rs`) also retries once with `effort = None` when the error is the reasoning-exhausted one: `LlmError::Invalid` whose message contains `exhausted max_tokens during reasoning`. This applies to every client that returns that error (today `openai.rs`).
- When the retry also fails, its error is returned as today.

### UI (`web/src/lib/components/settings/`)

- **Limits & Budgets** gets a **Reasoning token limit** field: a `SegmentedControl` with **Default / Custom / Unlimited**, and a `NumberField` (unit "tokens", range 1,024–200,000) shown for Custom.
- Help text: "Extra output tokens a reasoning model may spend thinking, on top of its answer. Unlimited does not apply to Anthropic, which always needs a cap."

## Tests

- DB: settings round-trip with `NULL`, `0` and a number; the CHECK rejects `500`.
- LLM: OpenAI-compatible request body has no max-tokens field when Unlimited and `max_tokens + N` when Custom; Gemini Unlimited sends `thinkingBudget: -1` and no `maxOutputTokens`; Anthropic Unlimited keeps the default cap; a reasoning-exhausted reply is retried once without reasoning and succeeds; the router passes the setting through.
- API: `PUT` with absent / `null` / `0` / `48000` / `500` (422).

## Docs

`docs/SPEC.md` (settings schema and migration list, Settings API, §6 LLM reserve and fallback, §9 Settings page, §10 entry). Mark this spec implemented.

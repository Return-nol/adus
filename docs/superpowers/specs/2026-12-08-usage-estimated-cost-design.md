# Estimated cost on Token usage

Date: 2026-12-08 · Status: implemented

> Supersedes the `"USD cost calculation are out of scope"` clause in [SPEC.md](../../SPEC.md) §1 once implemented.

## Why & Goals

Adus already records per-call `model`, `provider_id`, `input_tokens` (cached included), `output_tokens`, `cache_read_tokens`, and `cache_write_tokens` in `llm_usage`, and displays token counts on `/usage`. Operators need direct visibility into **estimated USD spend** on `/usage` (totals, daily trend, and per-dimension breakdown) without exporting token counts to calculate costs manually.

- **Hybrid pricing model:** Works out of the box and offline via an embedded built-in catalog, supports on-demand **Sync** from `models.dev` and OpenRouter by admins, and allows admin **custom overrides** (including `$0` rates for self-hosted/local models).
- **Compute-on-read:** Costs are computed dynamically at query time from current rates so historical `llm_usage` rows are priced retroactively and rate corrections apply immediately without backfills.
- **RBAC:** Any signed-in user (`CurrentUser`) can view estimated costs and inspect model pricing read-only; only `admin` (`AdminUser`) can add/edit/delete custom overrides and trigger catalog sync.
- **Honest partial handling:** Unpriced models display `—`; aggregated rows/totals sum priced models and surface a **Partial** indicator when any tokens lack a rate.

## Non-Goals

- No cost display on `/reviews` or in `@adudu` PR summary comments.
- No multi-currency or FX conversion (USD `$` only).
- No historical rate versioning / effective-date tracking or per-call `cost_usd` snapshots on `llm_usage`.
- No budget alerts, hard spending caps, or provider billing tiering (e.g. >200k long-context surcharges or 5m vs 1h prompt-cache TTL tiers). Numbers are estimates, not invoice reconciliation.

## Assumptions & Non-Functional Requirements

- **Units:** All rates are stored and edited in **USD per 1 million tokens** (`$/1M`).
- **Cache-inclusive token math:** Because `llm_usage.input_tokens` includes `cache_read_tokens` and `cache_write_tokens`, `uncached_input = max(0, input_tokens - cache_read_tokens - cache_write_tokens)`. When `cache_read_per_m` or `cache_write_per_m` is `NULL`, it falls back to `input_per_m`.
- **Performance:** `/usage/daily` and `/usage/breakdown` (up to 366 days) remain fast (< ~200 ms across hundreds of thousands of `llm_usage` rows) via SQL aggregation per `(dimension, model)` combined with in-memory Rust cost resolution.
- **Scale:** Single-tenant installation; tens–hundreds of repositories, hundreds of thousands to millions of `llm_usage` rows per year, and hundreds–thousands of catalog models.
- **Security & Privacy:** On-demand sync uses a dedicated HTTPS-only `reqwest::Client` (`https_only(true)`, max 3 redirects, 20 s timeout, 10 MiB body cap, no auth headers) restricted to two fixed allowlisted public URLs (`https://models.dev/api.json` and `https://openrouter.ai/api/v1/models`). Zero automatic outbound calls at startup or during `/usage` reads.
- **Reliability:** Fully functional offline/air-gapped via the embedded catalog; failed sync never deletes or overwrites prior synced rows or admin custom overrides.
- **Maintenance:** The embedded catalog lives as a single JSON asset (`include_str!`), updated on Adus releases without SQL migrations; custom overrides are stored separately from synced rows.

## Approaches Considered

1. **Option 1 (Chosen) — SQL aggregation per `(dimension, model)` + `model_pricing` (`custom` & `synced`) + embedded fallback in Rust:**
   - Postgres aggregates `llm_usage` by `(date, model)` or `(dimension, model)` (reducing hundreds of thousands of rows to tens–hundreds of groups), while Rust resolves rates (`custom` → `synced` → `embedded`), normalizes model names, and computes USD totals.
   - Keeps SQL simple, avoids migration churn on embedded catalog updates, keeps durable state in Postgres, and makes matching/math straightforward to unit-test.
2. **Option 2 (Rejected) — Full SQL `LEFT JOIN` with migration-seeded embedded catalog:**
   - Requires regex/prefix matching in SQL `LATERAL` joins over large tables and a new SQL migration for every release price update.
3. **Option 3 (Rejected) — Admin overrides in Postgres + synced catalog in Redis:**
   - Splits durable pricing state across two stores; Redis in Adus is used for ephemeral queue/lock/cache state.

## Decision Log

| # | Decision | Alternatives Considered | Rationale |
|---|----------|------------------------|-----------|
| 1 | **Hybrid pricing**: embedded catalog + on-demand Sync (`models.dev` & OpenRouter) + admin custom overrides | Manual only; embedded only; periodic auto-sync; provider response cost field | Works out-of-the-box & offline-safe, allows fast price updates without waiting for Adus releases, never overwrites custom/local rates |
| 2 | Display estimated cost **only on `/usage`** | Also show on `/reviews` or `@adudu` PR comments | Keeps scope focused and YAGNI; `/usage` is the dedicated token analytics surface |
| 3 | **Compute-on-read** from current rates | Snapshot `cost_usd` per `llm_usage` row; hybrid snapshot + fallback | Retroactively prices historical data, reflects rate edits immediately, avoids altering `llm_usage` |
| 4 | Manage pricing via a **`Model pricing` Sheet** on `/usage` (admin edit/sync, user read-only) | New section in `/settings`; per-provider form in `/ai-providers` | Close to cost figures & unpriced models; `Sheet` matches `web/AGENTS.md` for list + form workflows |
| 5 | Unpriced models show `—`; aggregations sum priced tokens with a **Partial** indicator | Aggregations show `—` if any model is unpriced; treat unpriced as `$0` | Remains useful when one local/new model is unpriced while staying honest that totals are incomplete |
| 6 | SQL aggregation per `(dimension, model)` + Rust resolution (`model_pricing` PK `(model_id, source)` + embedded JSON) | Full SQL `LEFT JOIN` + seeded migrations; synced cache in Redis | Fast queries, clean unit-testable Rust matching/math, single durable store (Postgres), resetting an override falls back cleanly |
| 7 | Pass `model_id` in JSON body (`PUT`) / query param (`DELETE`), not URL path segments | `PUT/DELETE /usage/pricing/{model_id}` | Avoids reverse-proxy path-encoding issues for `provider/model` slugs containing `/` |

## Design

### Database Schema (`migrations/0014_model_pricing.sql`)

- `CREATE TYPE pricing_source AS ENUM ('custom', 'synced');`
- `model_pricing`:
  - `model_id text NOT NULL` (normalized trimmed lowercase)
  - `source pricing_source NOT NULL`
  - `input_per_m double precision NOT NULL CHECK (input_per_m >= 0 AND input_per_m <= 10000 AND input_per_m = input_per_m)`
  - `output_per_m double precision NOT NULL CHECK (output_per_m >= 0 AND output_per_m <= 10000 AND output_per_m = output_per_m)`
  - `cache_read_per_m double precision NULL CHECK (cache_read_per_m IS NULL OR (cache_read_per_m >= 0 AND cache_read_per_m <= 10000 AND cache_read_per_m = cache_read_per_m))`
  - `cache_write_per_m double precision NULL CHECK (cache_write_per_m IS NULL OR (cache_write_per_m >= 0 AND cache_write_per_m <= 10000 AND cache_write_per_m = cache_write_per_m))`
  - `updated_at timestamptz NOT NULL DEFAULT now()`
  - `PRIMARY KEY (model_id, source)`
- `last_synced_at` is derived via `SELECT MAX(updated_at) FROM model_pricing WHERE source = 'synced'` (no extra metadata table).

### Crate Placement

- `crates/db/src/pricing.rs`: CRUD for `model_pricing` (`list`, `upsert_custom`, `delete_custom`, `replace_synced`, `upsert_synced`).
- `crates/db/src/usage.rs`: model-grouped queries (`daily_by_model`, `breakdown_by_model`) alongside existing `daily` / `breakdown`.
- `crates/server/src/pricing.rs`: embedded catalog (`include_str!`), pure-Rust model matcher & cost calculator, and the on-demand HTTPS sync client for `models.dev` and OpenRouter.
- This keeps workspace crate dependencies strictly acyclic without adding `serde_json` to `adus-core` or `adus-db`.

### Model Name Resolution & Cost Math

- **Tier precedence:** `custom` (DB) → `synced` (DB) → `embedded` (binary).
- **Normalization:** trim whitespace, lowercase, strip leading `models/` (Gemini prefix).
- **Lookup chain** (checked in order; first match wins, preserving tier precedence):
  1. Exact match (preserves `:free` and variant suffixes as exact matches; never strips `:free` into a paid model).
  2. Strip trailing dated snapshot suffix (`-YYYY-MM-DD` or `-YYYYMMDD`, e.g. `claude-sonnet-4-5-20250929` → `claude-sonnet-4-5`).
  3. Strip `provider/` prefix (e.g. `openai/gpt-5` → `gpt-5`) and normalize minor-version `.` ↔ `-` (`claude-sonnet-4.5` ↔ `claude-sonnet-4-5`).
- **Cost formula per `(group, model)` aggregate:**
  - `uncached_input = input_tokens.saturating_sub(cache_read_tokens + cache_write_tokens)` (clamped `>= 0`).
  - `cache_read_rate = rate.cache_read_per_m.unwrap_or(rate.input_per_m)`.
  - `cache_write_rate = rate.cache_write_per_m.unwrap_or(rate.input_per_m)`.
  - `cost_usd = (uncached_input * rate.input_per_m + cache_read_tokens * cache_read_rate + cache_write_tokens * cache_write_rate + output_tokens * rate.output_per_m) / 1_000_000.0`.

### REST API Contract (`/api/v1/usage/*`)

- `GET /api/v1/usage/daily` & `GET /api/v1/usage/breakdown` (`CurrentUser`):
  - Add two additive fields to each returned item:
    - `estimated_cost_usd: Option<f64>` — `null` when all non-zero tokens in that day/row belong to unpriced models; `0.0` for empty days or `$0`-priced models; summed USD otherwise.
    - `unpriced_tokens: i64` — sum of `input_tokens + output_tokens` for unpriced models (`0` when 100% priced).
- `GET /api/v1/usage/pricing` (`CurrentUser`):
  - Returns `{ last_synced_at, synced_count, embedded_count, items }`.
  - Combines models in use (`llm_usage` + `ai_providers.primary_model` / `fast_model`), all `custom` overrides, and `synced`/`embedded` catalog entries.
  - Each item includes `model_id`, `in_use` (`bool`), `effective` (rate object or `null`), `source` (`"custom" | "synced" | "embedded" | null`), `default_rate` (the underlying `synced`/`embedded` rate when overridden, or `null`), and `updated_at`.
- `PUT /api/v1/usage/pricing` (`AdminUser`, `ApiJson`):
  - Upserts a `source = 'custom'` row. Body: `{ model_id, input_per_m, output_per_m, cache_read_per_m?, cache_write_per_m? }`.
  - Validates `model_id` non-blank ≤ 200 chars and finite rates in `0..=10000` (`422 validation_error`).
- `DELETE /api/v1/usage/pricing?model_id=…` (`AdminUser`, `ApiQuery`):
  - Deletes the `source = 'custom'` row for `model_id` (`204`, or `404 not_found` if no custom override exists).
- `POST /api/v1/usage/pricing/sync` (`AdminUser`):
  - Single-flight guarded (`409 sync_in_progress` if a sync is already running).
  - Fetches `https://models.dev/api.json` (preferring canonical direct providers `openai`, `anthropic`, `google`, `deepseek`, `xai`, `mistral` for bare IDs) and `https://openrouter.ai/api/v1/models` (converting `$/token` → `$/1M`, skipping negative/`-1` sentinels, authoritative for `provider/model` slugs).
  - Both succeed → atomically replace all `source = 'synced'` rows in one transaction.
  - One succeeds → upsert entries from the succeeding source without deleting existing `synced` rows from the other source; returns `200` with per-source status so the UI can warn about the partial failure.
  - Both fail → `502` without modifying the database.
  - Custom (`source = 'custom'`) rows are never touched by sync.

### Frontend UX (`web/src/routes/(app)/usage/` & `web/src/lib/components/usage/`)

Follows [web/AGENTS.md](../../../web/AGENTS.md) and [DESIGN.md](../../DESIGN.md) (English UI copy, `#lib/...` imports, warm neutral palette + `#ff4f00` accent, `StatusPill tone="warning"` reserved for Partial/Unpriced indicators):

- **`Page.Actions`:** Add outline **`Model pricing`** button next to the date-range picker and Refresh (visible to all signed-in users; admin-only controls inside the sheet are hidden/gated via `session.user.role`).
- **Totals (`StatTile size="lg"`, `lg:grid-cols-5`):** Add **`Estimated cost`** tile (`$12.34`, 4 decimals when `< $0.01`, full precision in `title`):
  - 100% priced: hint *"Based on current rates"*.
  - Partial: `StatusPill tone="warning"` *"Partial"* + unpriced token count.
  - All unpriced: value `—`, hint *"No model rates configured"*.
- **Daily chart:** Add `SegmentedControl` in `Section.Actions` to toggle **`Tokens`** (stacked Input/Output) ↔ **`Cost`** (daily USD bars, `var(--chart-1)`).
- **Breakdown (`Rows.*`):** Add right-aligned mono **`Est. cost`** column (`$12.34`, `$12.34*` with tooltip *"Partial — excludes X unpriced tokens"*, or `—`), plus total estimated cost in `Section.Footer`.
- **Pricing `Sheet` (`usage/pricing-sheet.svelte`, `sm:max-w-[640px]`):**
  - Fetches `GET /api/v1/usage/pricing` when opened.
  - Top bar shows sync status (*"Last synced …"* / *"Using built-in catalog"*) and, for admins, **`Sync catalog`** and **`Add custom rate`** buttons.
  - Filter bar: `SearchInput` + `SegmentedControl` (`In use` [default, unpriced sorted first] / `Custom` / `All`).
  - Rows show `model_id`, source badge (`Custom` / `Synced` / `Built-in` / `Unpriced`), and rates (`In / Out / Cache R / Cache W $/1M`). Admins get **Edit** (4 `$/1M` numeric inputs, cache optional) and **Reset** (deletes `custom` override via `confirm(...)`). Any mutation calls `reload()` so `/usage` updates immediately.

## Error Handling & Edge Cases

- **Concurrent sync:** Single-flight guard returns `409 sync_in_progress`.
- **Malformed upstream entries:** Entries with negative prices (e.g. `"-1"`), `NaN`, `Infinity`, or `> 10000` are skipped individually; a source fails only on HTTP/transport/JSON error or zero valid entries.
- **`$0` models:** A configured or cataloged `$0` rate (e.g. `:free` or local Ollama/vLLM) counts as priced (`estimated_cost_usd: Some(0.0)`, `unpriced_tokens: 0`) so admins can clear *Partial* warnings for self-hosted models.
- **0-token failed calls:** Calls with `input_tokens == 0 && output_tokens == 0` never trigger unpriced warnings.
- **Cache overflow:** If an `openai_compatible` proxy reports `cache_read + cache_write > input_tokens`, `uncached_input` clamps to `0` via `saturating_sub`.
- **Deleted FKs:** Usage rows whose repository/provider/key was deleted (`NULL` FK) still retain `llm_usage.model` and are priced normally.

## Testing Strategy & Docs Sync

- **Unit tests (`crates/server/src/pricing.rs`):** Tier precedence (`custom > synced > embedded`), model name normalization (dated suffixes, `provider/`, `.`↔`-`, `:free` preservation), cache clamping math, and `models.dev` / OpenRouter payload parsing.
- **DB tests (`#[sqlx::test(migrations = "../../migrations")]`):** `model_pricing` isolation between `custom` and `synced`, and model-grouped `usage` queries.
- **Server integration tests (`crates/server/tests/usage.rs`, `wiremock`):** `estimated_cost_usd` & `unpriced_tokens` on `/usage/daily` and `/usage/breakdown`, RBAC (`user` read-only vs `admin` write/sync), `/` in `model_id`, `422` validation, and sync scenarios (full, partial, both-fail `502`, concurrent `409`).
- **Frontend verification:** `pnpm -C web check`, `pnpm -C web build`, `svelte-autofixer`, and code inspection (no headless browser automation per `AGENTS.md`).
- **SDD completion docs sync:** Upon implementation completion, update [docs/SPEC.md](../../SPEC.md) (§1 scope note, §3.1 schema/migrations, §4 API, §6.2 usage, §10 changelog), check [docs/ARCHITECTURE.md](../../ARCHITECTURE.md), and mark this spec `Status: implemented`.

## Clean-Room Note

Written fresh from Adus's existing codebase and public API schemas (`models.dev` and OpenRouter). No Kodus code was consulted.

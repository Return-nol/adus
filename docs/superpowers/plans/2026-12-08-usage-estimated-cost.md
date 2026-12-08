# Estimated Cost on Token Usage Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add estimated USD cost visibility to the `/usage` dashboard (StatTile, Tokens/Cost daily chart toggle, breakdown column & footer) backed by a hybrid pricing system (embedded catalog + admin on-demand sync from `models.dev` & OpenRouter + admin custom overrides) computed dynamically on read.

**Architecture:** Postgres stores `custom` and `synced` model rates in `model_pricing` (PK `(model_id, source)`) and aggregates `llm_usage` per `(date/dimension, model)`. `adus-server` resolves effective rates (`custom` → `synced` → embedded JSON catalog) with normalized model-name matching, calculates cache-inclusive USD cost, and exposes `/api/v1/usage/pricing` CRUD + single-flight HTTPS sync.

**Tech Stack:** Rust (`tokio`, `sqlx` runtime queries, `axum`, `reqwest`, `serde_json`, `wiremock`), Postgres migration `0014`, SvelteKit 5 runes + TypeScript + `shadcn-svelte` (`Sheet`, `StatTile`, `Rows`, `SegmentedControl`, `LayerChart`).

**Spec:** `docs/superpowers/specs/2026-12-08-usage-estimated-cost-design.md`

**Branch setup note:** Before Task 1 commits, create a fresh feature branch `feat/usage-estimated-cost` from `origin/main` (carrying the untracked spec & plan files).

---

## Global Constraints

- **Migration (`migrations/0014_model_pricing.sql`):**
  - `CREATE TYPE pricing_source AS ENUM ('custom', 'synced');`
  - `CREATE TABLE model_pricing (model_id text NOT NULL, source pricing_source NOT NULL, input_per_m double precision NOT NULL, output_per_m double precision NOT NULL, cache_read_per_m double precision NULL, cache_write_per_m double precision NULL, updated_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY (model_id, source))` with `CHECK` constraints enforcing `>= 0`, `<= 10000`, and non-NaN (`x = x`).
- **Crate boundaries:**
  - `crates/db/src/pricing.rs`, `crates/db/src/usage.rs`, `crates/server/src/pricing.rs`, `crates/server/src/pricing_catalog.json`, `crates/server/src/api/usage.rs`, `crates/server/src/state.rs`.
  - Keep the workspace dependency graph acyclic (do not add `serde_json` to `adus-core` or `adus-db`).
- **Cost math & matching invariants:**
  - Rates are USD per 1M tokens (`$/1M`); `0.0` is a valid priced rate (`Some(0.0)`, `unpriced_tokens: 0`).
  - `uncached_input = input_tokens.saturating_sub(cache_read_tokens.saturating_add(cache_write_tokens))` (clamped `>= 0`).
  - `cache_read_per_m` / `cache_write_per_m` fall back to `input_per_m` when `None`.
  - Tier precedence: `custom` → `synced` → `embedded`.
  - Lookup chain on normalized `model_id` (trim, lowercase, strip leading `models/`):
    1. Exact match (never strip `:free` into a paid model).
    2. Strip trailing `-YYYY-MM-DD` / `-YYYYMMDD`.
    3. Strip `provider/` prefix and normalize minor version `.` ↔ `-` (`4.5` ↔ `4-5`).
  - Zero-token rows (`input_tokens == 0 && output_tokens == 0`) never increment `unpriced_tokens`.
  - `estimated_cost_usd` is `None` only when `unpriced_tokens > 0` and no priced model contributed to that day/row; `Some(0.0)` for empty days or `$0` models; `Some(sum)` otherwise.
- **Sync safety:**
  - Dedicated HTTPS-only `reqwest::Client` in production (`https_only(true)`, `redirect::Policy::limited(3)`, 20 s timeout, streamed body capped at 10 MiB, no auth headers) targeting only `https://models.dev/api.json` and `https://openrouter.ai/api/v1/models`.
  - Single-flight guard (`AtomicBool` + RAII drop guard) returning `409 sync_in_progress`.
  - Both sources succeed → atomic replace of `source = 'synced'`; 1 source succeeds → `UPSERT` succeeding source only (preserving other source's rows) + `200` with per-source status; both fail → `502` without modifying DB; `source = 'custom'` is never touched.
- **API rules:**
  - `ApiJson<T>`, `ApiQuery<T>`, `ApiError` only.
  - `model_id` passed in JSON body (`PUT /api/v1/usage/pricing`) and query param (`DELETE /api/v1/usage/pricing?model_id=…`), never in URL path segments.
- **Rust rules (`AGENTS.md`):**
  - Runtime `sqlx::query` / `query_as` + `#[derive(FromRow)]`, never `query!` macros.
  - Zero `.unwrap()` / `.expect()` outside tests.
  - Never hold `std::sync::RwLock` across `.await`.
- **Web rules (`web/AGENTS.md` & `docs/DESIGN.md`):**
  - English UI copy, `#lib/...` imports (never `$lib`), OKLCH warm neutral + `#ff4f00` accent (`StatusPill tone="warning"` only for Partial/Unpriced).
  - `Sheet` sized with `data-[side=right]:w-full data-[side=right]:sm:max-w-[640px]`.
  - Mutations via `api()` + `reload()`, destructive reset via `confirm()`.
  - Verify with `pnpm -C web check`, `pnpm -C web build`, and `npx @sveltejs/mcp svelte-autofixer <file>` (no headless browser automation).
- **Commands:**
  - Dev services: `docker compose -f docker-compose.dev.yml -p adus-dev up -d`
  - Rust: `cargo test --workspace -j 2`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`
  - Web: `pnpm -C web check`, `pnpm -C web build`
- **Clean-room and no-assumption rule (verbatim from `AGENTS.md`):**
  1. Kodus community code (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. Kodus enterprise code (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. Order of authority: the task brief (or active unmerged change spec), then `docs/SPEC.md` (and `DESIGN.md` for `web/`), then `AGENTS.md` and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. Openness: every implementer report lists its assumptions under an `"Assumptions"` heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. Reviewers flag as Important any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing `docs/SPEC.md` updates when SDD completes.
  5. Plans and prompts: every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.

## Review Focus

1. **`custom` vs `synced` isolation:** Syncing never touches `custom` rows, and deleting a `custom` override restores the underlying `synced`/`embedded` rate.
2. **Partial sync failure:** When 1 upstream fails and 1 succeeds, previously synced entries from the failing source survive (`UPSERT`, not full `DELETE`); when both fail (`502`), DB is untouched.
3. **Model matching edge cases:** `:free` stays `$0` (never falls back to paid model), dated snapshots (`-YYYY-MM-DD`, `-YYYYMMDD`) and `provider/model` + `.`↔`-` match cleanly, and cache overflow (`cache_read + cache_write > input`) clamps to `0`.
4. **Unpriced vs `$0` vs 0-token failed calls:** `$0` custom/free models yield `estimated_cost_usd: 0.0, unpriced_tokens: 0`; failed 0-token calls never trigger `unpriced_tokens`; mixed days/rows yield `Some(partial_sum)` + `unpriced_tokens > 0`.
5. **RBAC & proxy-safe URLs:** `user` can read `/usage/pricing` (`200`) and gets `403` on `PUT`/`DELETE`/`POST sync`; `model_id` containing `/` (`anthropic/claude-sonnet-4.5`) round-trips cleanly via body + query param.

---

### Task 1: Schema (`0014_model_pricing.sql`), `adus_db::pricing`, and model-grouped usage queries

**Files:**
- Create: `migrations/0014_model_pricing.sql`
- Create: `crates/db/src/pricing.rs`
- Modify: `crates/db/src/lib.rs`
- Modify: `crates/db/src/usage.rs`
- Modify: `crates/db/tests/usage.rs`

**Interfaces:**
- `PricingSource { Custom, Synced }` (`#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]`, `#[sqlx(type_name = "pricing_source", rename_all = "snake_case")]`, `#[serde(rename_all = "snake_case")]`)
- `ModelPricing { pub model_id: String, pub source: PricingSource, pub input_per_m: f64, pub output_per_m: f64, pub cache_read_per_m: Option<f64>, pub cache_write_per_m: Option<f64>, pub updated_at: DateTime<Utc> }` (`#[derive(Debug, Clone, FromRow)]`)
- `PricingInput { pub model_id: String, pub input_per_m: f64, pub output_per_m: f64, pub cache_read_per_m: Option<f64>, pub cache_write_per_m: Option<f64> }` (`#[derive(Debug, Clone)]`)
- `pricing::list(pool: &PgPool) -> Result<Vec<ModelPricing>>`
- `pricing::upsert_custom(pool: &PgPool, input: &PricingInput) -> Result<ModelPricing>`
- `pricing::delete_custom(pool: &PgPool, model_id: &str) -> Result<bool>`
- `pricing::replace_synced(pool: &PgPool, rows: &[PricingInput]) -> Result<usize>` (single tx: `DELETE WHERE source = 'synced'` + batched `UNNEST` insert)
- `pricing::upsert_synced(pool: &PgPool, rows: &[PricingInput]) -> Result<usize>` (single tx: batched `UNNEST` insert `ON CONFLICT (model_id, source) DO UPDATE`)
- `pricing::last_synced_at(pool: &PgPool) -> Result<Option<DateTime<Utc>>>`
- `usage::DailyModelUsage { pub date: NaiveDate, pub model: String, pub input_tokens: i64, pub output_tokens: i64, pub cache_read_tokens: i64, pub cache_write_tokens: i64, pub calls: i64, pub failed_calls: i64 }` (`#[derive(Debug, FromRow)]`)
- `usage::BreakdownModelUsage { pub id: Option<Uuid>, pub label: String, pub model: String, pub input_tokens: i64, pub output_tokens: i64, pub cache_read_tokens: i64, pub cache_write_tokens: i64, pub calls: i64 }` (`#[derive(Debug, FromRow)]`)
- `usage::daily_by_model(pool: &PgPool, from: NaiveDate, to: NaiveDate) -> Result<Vec<DailyModelUsage>>`
- `usage::breakdown_by_model(pool: &PgPool, by: BreakdownBy, from: NaiveDate, to: NaiveDate) -> Result<Vec<BreakdownModelUsage>>`
- `usage::used_models(pool: &PgPool) -> Result<Vec<String>>` (UNION of distinct non-empty `llm_usage.model`, `ai_providers.primary_model`, `ai_providers.fast_model`)

- [ ] **Step 1: Cut feature branch from `origin/main` (if not already on it)**

Run: `git checkout -b feat/usage-estimated-cost origin/main`
Expected: Switched to a new branch `feat/usage-estimated-cost` with the untracked spec and plan files preserved.

- [ ] **Step 2: Write failing tests**

In `crates/db/src/pricing.rs` (`#[cfg(test)] mod tests`):
- `custom_and_synced_are_isolated_and_replace_keeps_custom`:
  - Insert `custom` row (`gpt-5`, `1.25`/`10.0`) and `synced` rows (`gpt-5` `9.9`/`9.9`, `claude-sonnet-4-5` `3.0`/`15.0`).
  - Call `replace_synced` with `[("gemini-2.5-pro", 1.25, 10.0)]`.
  - Assert `custom` `gpt-5` is untouched, `claude-sonnet-4-5` was removed, `gemini-2.5-pro` is present, and `last_synced_at` is `Some(_)`.
  - Call `upsert_synced` with `[("claude-sonnet-4-5", 3.0, 15.0)]` and assert both `gemini-2.5-pro` and `claude-sonnet-4-5` exist.
  - Call `delete_custom("gpt-5")` → `true`, second call → `false`.

In `crates/db/tests/usage.rs`:
- `model_grouped_queries_and_used_models`:
  - Insert usage rows across two models (`gpt-5` and `claude-sonnet-4-5`) on the same day and repository/provider, plus an `ai_providers` row with `primary_model = "gpt-5"`, `fast_model = Some("gpt-5-mini")`.
  - Assert `daily_by_model` returns separate rows per `(date, model)` with exact token sums.
  - Assert `breakdown_by_model(BreakdownBy::Provider, ...)` returns separate rows per `(provider, model)` with exact sums.
  - Assert `used_models` contains `"gpt-5"`, `"claude-sonnet-4-5"`, and `"gpt-5-mini"`.

- [ ] **Step 3: Run DB tests to verify failure**

Run: `cargo test -j 2 -p adus-db`
Expected: Compile error (`pricing` module, `daily_by_model`, `breakdown_by_model`, `used_models` do not exist yet).

- [ ] **Step 4: Create `migrations/0014_model_pricing.sql` and implement `crates/db/src/pricing.rs`, `crates/db/src/lib.rs`, and `crates/db/src/usage.rs`**

In `migrations/0014_model_pricing.sql`:
```sql
CREATE TYPE pricing_source AS ENUM ('custom', 'synced');

CREATE TABLE model_pricing (
    model_id          text NOT NULL,
    source            pricing_source NOT NULL,
    input_per_m       double precision NOT NULL
        CHECK (input_per_m >= 0 AND input_per_m <= 10000 AND input_per_m = input_per_m),
    output_per_m      double precision NOT NULL
        CHECK (output_per_m >= 0 AND output_per_m <= 10000 AND output_per_m = output_per_m),
    cache_read_per_m  double precision NULL
        CHECK (cache_read_per_m IS NULL OR (cache_read_per_m >= 0 AND cache_read_per_m <= 10000 AND cache_read_per_m = cache_read_per_m)),
    cache_write_per_m double precision NULL
        CHECK (cache_write_per_m IS NULL OR (cache_write_per_m >= 0 AND cache_write_per_m <= 10000 AND cache_write_per_m = cache_write_per_m)),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (model_id, source)
);
```

In `crates/db/src/pricing.rs`:
- Implement `list`, `upsert_custom`, `delete_custom`, `replace_synced`, `upsert_synced`, `last_synced_at` using runtime `sqlx::query` / `sqlx::query_as` and `UNNEST($1::text[], $2::double precision[], $3::double precision[], $4::double precision[], $5::double precision[])` inside a transaction for batched sync writes.

In `crates/db/src/usage.rs`:
- Extract a small helper `breakdown_parts(by: BreakdownBy)` shared by `breakdown` and `breakdown_by_model` so join/label SQL is never duplicated.
- Implement `daily_by_model`, `breakdown_by_model`, and `used_models`.

- [ ] **Step 5: Run DB tests to verify pass**

Run: `cargo test -j 2 -p adus-db`
Expected: All `adus-db` tests pass.

- [ ] **Step 6: Commit**

```bash
git add migrations/0014_model_pricing.sql crates/db/src/pricing.rs crates/db/src/lib.rs crates/db/src/usage.rs crates/db/tests/usage.rs
git commit -m "feat(db): model pricing table and model-grouped usage queries"
```

---

### Task 2: Pricing resolver, embedded catalog, and `models.dev` + OpenRouter sync client

**Files:**
- Create: `crates/server/src/pricing_catalog.json`
- Create: `crates/server/src/pricing.rs`
- Modify: `crates/server/src/lib.rs`
- Modify: `crates/server/src/state.rs`
- Modify: `crates/adus/src/main.rs`
- Modify: `crates/server/tests/common/mod.rs`

**Interfaces:**
- `Rate { pub input_per_m: f64, pub output_per_m: f64, pub cache_read_per_m: Option<f64>, pub cache_write_per_m: Option<f64> }` (`#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]`)
- `RateSource { Custom, Synced, Embedded }` (`#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]`, `#[serde(rename_all = "snake_case")]`)
- `ResolvedRate { pub rate: Rate, pub source: RateSource }`
- `PricingTable`:
  - `pub fn new(db_rows: &[ModelPricing]) -> Self`
  - `pub fn resolve(&self, model: &str) -> Option<ResolvedRate>`
  - `pub fn default_rate(&self, model: &str) -> Option<ResolvedRate>` (ignores `custom`)
  - `pub fn estimate_cost(&self, model: &str, input: i64, output: i64, cache_read: i64, cache_write: i64) -> Option<f64>`
  - `pub fn catalog_items(&self, db_rows: &[ModelPricing], used_models: &[String]) -> Vec<PricingItem>`
  - `pub fn embedded_count(&self) -> usize`
  - `pub fn synced_count(&self) -> usize`
- `PricingSync`:
  - `#[derive(Clone)]` holding `in_flight: Arc<AtomicBool>`, `http: reqwest::Client`, `models_dev_url: String`, `openrouter_url: String`.
  - `Default::default()` constructs `reqwest::Client::builder().https_only(true).redirect(reqwest::redirect::Policy::limited(3)).timeout(Duration::from_secs(20)).build()` (with fallback `reqwest::Client::new()` only if builder fails, no `.unwrap()`) and points to `https://models.dev/api.json` & `https://openrouter.ai/api/v1/models`.
  - `pub fn with_urls(models_dev_url: String, openrouter_url: String) -> Self` (HTTP client without `https_only` for local `wiremock` tests).
  - `pub async fn sync(&self, db: &PgPool) -> Result<SyncReport, SyncError>`

- [ ] **Step 1: Write failing unit tests in `crates/server/src/pricing.rs`**

Test cases:
1. `embedded_catalog_parses_and_stays_within_bounds`: every entry in `pricing_catalog.json` has finite `0..=10000` rates.
2. `precedence_and_normalization_and_free_suffix`:
   - `custom` overrides `synced` overrides `embedded`.
   - `models/gemini-2.5-pro` matches `gemini-2.5-pro`.
   - `claude-sonnet-4-5-20250929` and `gpt-5-2025-08-07` strip dated suffixes.
   - `openai/gpt-5` strips `provider/` prefix; `claude-sonnet-4.5` ↔ `claude-sonnet-4-5`.
   - `anthropic/claude-sonnet-4.5:free` does **not** fall back to paid `claude-sonnet-4.5` when `:free` is unpriced, and returns `0.0` when `:free` is `$0`.
3. `cost_math_handles_cache_fallback_and_clamping`:
   - Uncached input + cache read + cache write + output math.
   - `None` cache rates fall back to `input_per_m`.
   - `cache_read + cache_write > input_tokens` clamps `uncached_input` to `0`.
   - `$0` model returns `Some(0.0)`.
4. `parsers_skip_invalid_entries_and_prefer_canonical_providers`:
   - `parse_models_dev` prefers `anthropic` / `openai` / `google` over third-party providers for bare IDs, skips negative/NaN/`>10000` entries.
   - `parse_openrouter` converts `$/token` to `$/1M`, skips `"-1"` sentinels, preserves `provider/model` and `:free` slugs.

- [ ] **Step 2: Run unit tests to verify failure**

Run: `cargo test -j 2 -p adus-server --lib pricing`
Expected: Compile error (`pricing` module does not exist).

- [ ] **Step 3: Create `crates/server/src/pricing_catalog.json`, `crates/server/src/pricing.rs`, and wire `AppState`**

- Create `crates/server/src/pricing_catalog.json` with a curated map of current OpenAI, Anthropic, Google Gemini, DeepSeek, and xAI model rates (`input_per_m`, `output_per_m`, `cache_read_per_m`, `cache_write_per_m`).
- Implement `crates/server/src/pricing.rs` (`Rate`, `RateSource`, `ResolvedRate`, `PricingTable`, `PricingItem`, `PricingSync`, `SyncReport`, `SyncError`, `parse_models_dev`, `parse_openrouter`, `read_capped` 10 MiB limit, RAII `InFlightGuard`).
- Export `pub mod pricing;` in `crates/server/src/lib.rs`.
- Add `pub pricing: PricingSync` to `AppState` in `crates/server/src/state.rs`.
- Initialize `pricing: PricingSync::default()` in `crates/adus/src/main.rs` (`build_state`) and `crates/server/tests/common/mod.rs` (`app_state`, plus `app_with_pricing`).

- [ ] **Step 4: Run `adus-server` lib tests to verify pass**

Run: `cargo test -j 2 -p adus-server --lib`
Expected: All `pricing` unit tests and existing lib tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/server/src/pricing_catalog.json crates/server/src/pricing.rs crates/server/src/lib.rs crates/server/src/state.rs crates/adus/src/main.rs crates/server/tests/common/mod.rs
git commit -m "feat(server): pricing resolver, embedded catalog, and sync client"
```

---

### Task 3: Usage & Pricing REST API endpoints and integration tests

**Files:**
- Modify: `crates/server/src/api/usage.rs`
- Modify: `crates/server/tests/usage.rs`

**Endpoints:**
- `GET /api/v1/usage/daily` (`CurrentUser`) → `Vec<DailyUsageResponse>` (adds `estimated_cost_usd: Option<f64>`, `unpriced_tokens: i64`).
- `GET /api/v1/usage/breakdown` (`CurrentUser`) → `Vec<UsageBreakdownResponse>` (adds `estimated_cost_usd: Option<f64>`, `unpriced_tokens: i64`).
- `GET /api/v1/usage/pricing` (`CurrentUser`) → `{ last_synced_at, synced_count, embedded_count, items }`.
- `PUT /api/v1/usage/pricing` (`AdminUser`, `ApiJson<UpsertPricing>`) → `200` with saved `PricingItem`, or `422 validation_error`.
- `DELETE /api/v1/usage/pricing?model_id=…` (`AdminUser`, `ApiQuery<ModelIdQuery>`) → `204` or `404 not_found`.
- `POST /api/v1/usage/pricing/sync` (`AdminUser`) → `200` `SyncReport`, `409 sync_in_progress`, or `502 pricing_sync_failed`.

- [ ] **Step 1: Update existing assertions and add new integration tests in `crates/server/tests/usage.rs`**

- Update `daily_usage_fills_missing_days_with_zero`, `breakdown_by_key_uses_label`, `breakdown_by_repository_uses_owner_name`, and `breakdown_by_repository_uses_azure_project_name` to expect `"estimated_cost_usd"` and `"unpriced_tokens"` (`gpt-x` is unpriced → `null` & `input + output`; empty days → `0.0` & `0`; 0-token failed calls do not add `unpriced_tokens`).
- Add:
  1. `daily_and_breakdown_compute_estimated_cost_and_partial_unpriced`
  2. `pricing_crud_supports_slashes_validation_and_rbac`
  3. `pricing_sync_handles_full_partial_and_total_failure` (using `wiremock::MockServer` + `app_with_pricing`)

- [ ] **Step 2: Run server usage tests to verify failure**

Run: `cargo test -j 2 -p adus-server --test usage`
Expected: FAIL because the new fields and `/usage/pricing*` routes are not implemented yet.

- [ ] **Step 3: Implement `crates/server/src/api/usage.rs`**

- Wire `/usage/pricing` (`GET`, `PUT`, `DELETE`) and `/usage/pricing/sync` (`POST`) in `routes()`.
- Update `daily` and `breakdown` handlers to load `usage::daily_by_model` / `usage::breakdown_by_model` + `pricing::list` and aggregate token totals + `estimated_cost_usd` + `unpriced_tokens` via `PricingTable`.
- Validate `UpsertPricing` (`model_id` trimmed non-empty ≤ 200 chars, finite rates in `0.0..=10_000.0`).
- Use `ApiJson<T>` and `ApiQuery<T>` exclusively.

- [ ] **Step 4: Run server usage tests to verify pass**

Run: `cargo test -j 2 -p adus-server --test usage`
Expected: All tests in `crates/server/tests/usage.rs` pass.

- [ ] **Step 5: Commit**

```bash
git add crates/server/src/api/usage.rs crates/server/tests/usage.rs
git commit -m "feat(server): estimated cost in usage API and model pricing endpoints"
```

---

### Task 4: Frontend Usage page — Estimated cost StatTile, Tokens/Cost chart toggle, and Breakdown column

**Files:**
- Modify: `web/src/lib/components/usage/usage.ts`
- Modify: `web/src/routes/(app)/usage/+page.svelte`

- [ ] **Step 1: Update `web/src/lib/components/usage/usage.ts`**

- Add `estimated_cost_usd: number | null` and `unpriced_tokens: number` to `Daily` and `BreakdownRow`.
- Add `Rate`, `RateSource`, `PricingItem`, `PricingCatalog`, `SyncReport` types for Task 5.
- Add `formatUsd(usd: number)` (`$12.34` for `>= 0.01`, `$0.0042` 4 decimals for `0 < usd < 0.01`, `$0.00` for `0`) and `formatUsdExact(usd: number)` (up to 6 decimals for `title` tooltips).
- Update `breakdownColumns` and `breakdownHeaders` to add `'Est. cost'` (`minmax(0,1fr) 8.5rem 6rem 6rem 6rem 6rem 6rem 4.5rem`).

- [ ] **Step 2: Update `web/src/routes/(app)/usage/+page.svelte`**

- Add `pricingOpen = $state(false)` and `chartMode = $state<'tokens' | 'cost'>('tokens')`.
- Add outline **`Model pricing`** button in `Page.Actions`.
- Update `totals` `$derived` to accumulate `cost`, `hasPriced`, and `unpricedTokens`.
- Expand Totals grid to `lg:grid-cols-5` and add the **`Estimated cost`** `StatTile size="lg"`:
  - Value: `totals.hasPriced ? formatUsd(totals.cost) : '—'`
  - Hint: if `totals.unpricedTokens > 0 && totals.hasPriced` → `<StatusPill tone="warning">Partial</StatusPill>` + unpriced token count; if `!totals.hasPriced && totals.input + totals.output > 0` → `"No model rates configured"`; else `"Based on current rates"`.
- Add `SegmentedControl` in daily chart `Section.Actions` (`Tokens` ↔ `Cost`), switching the `BarChart` series between stacked `input_tokens`/`output_tokens` and `estimated_cost_usd` (`var(--chart-1)`).
- Render **`Est. cost`** column in Breakdown `Rows.*` (`$12.34`, `$12.34*` with partial tooltip when `r.unpriced_tokens > 0`, or `—` when `r.estimated_cost_usd === null`), plus total estimated cost in `Section.Footer`.

- [ ] **Step 3: Run frontend check and `svelte-autofixer`**

Run:
- `pnpm -C web check`
- `npx @sveltejs/mcp svelte-autofixer web/src/routes/(app)/usage/+page.svelte`
Expected: 0 errors from `svelte-check` and no unresolved issues from `svelte-autofixer`.

- [ ] **Step 4: Commit**

```bash
git add web/src/lib/components/usage/usage.ts web/src/routes/(app)/usage/+page.svelte
git commit -m "feat(web): show estimated cost on token usage page"
```

---

### Task 5: Frontend Model Pricing slide-over Sheet (`pricing-sheet.svelte`)

**Files:**
- Create: `web/src/lib/components/usage/pricing-sheet.svelte`
- Modify: `web/src/routes/(app)/usage/+page.svelte`

- [ ] **Step 1: Create `web/src/lib/components/usage/pricing-sheet.svelte`**

- Right-hand `Sheet` (`data-[side=right]:w-full data-[side=right]:sm:max-w-[640px]`), matching `rule-sheet.svelte` layout.
- Fetches `GET /api/v1/usage/pricing` via `get(...)` whenever `open` opens (storing `items` in `$state.raw`, with loading & retry states).
- Checks `isAdmin = $derived(session.user?.role === 'admin')` from `#lib/session.svelte.js`.
- Top status bar: sync status (*"Last synced …"* or *"Using built-in catalog"*) + admin-only **`Sync catalog`** button (calls `POST /usage/pricing/sync`, shows toast with synced count or partial warning, reloads sheet + calls `onchanged()`) and **`Add custom rate`** button.
- Filter bar: `SearchInput` + `SegmentedControl` (`In use` [default] / `Custom` / `All` with counts).
- Compact inline form for adding/editing a model's rates (`model_id`, `input_per_m`, `output_per_m`, optional `cache_read_per_m`, optional `cache_write_per_m` in `$/1M`, client-side finite `0..=10000` validation + `PUT /usage/pricing`).
- Model list (`{#each filtered as item (item.model_id)}`): mono `model_id`, source badge (`Custom` / `Synced` / `Built-in` or `StatusPill tone="warning"` `Unpriced`), formatted rates (`In / Out / Cache R / Cache W`), admin **Edit** button, and admin **Reset** button (only when `item.source === 'custom'`, triggers `confirm(...)` → `DELETE /usage/pricing?model_id=${encodeURIComponent(item.model_id)}` → reloads sheet + `onchanged()`).

- [ ] **Step 2: Mount `PricingSheet` in `web/src/routes/(app)/usage/+page.svelte`**

- Import `PricingSheet` from `#lib/components/usage/pricing-sheet.svelte` and render `<PricingSheet bind:open={pricingOpen} onchanged={reload} />`.

- [ ] **Step 3: Run frontend check, build, and `svelte-autofixer`**

Run:
- `pnpm -C web check`
- `pnpm -C web build`
- `npx @sveltejs/mcp svelte-autofixer web/src/lib/components/usage/pricing-sheet.svelte`
- `npx @sveltejs/mcp svelte-autofixer web/src/routes/(app)/usage/+page.svelte`
Expected: `pnpm -C web check` reports 0 errors, `pnpm -C web build` succeeds, and `svelte-autofixer` reports no issues.

- [ ] **Step 4: Commit**

```bash
git add web/src/lib/components/usage/pricing-sheet.svelte web/src/routes/(app)/usage/+page.svelte
git commit -m "feat(web): add Model pricing sheet on usage page"
```

---

### Task 6: Sync `docs/SPEC.md`, mark spec implemented, and run full verification

**Files:**
- Modify: `docs/SPEC.md`
- Modify: `docs/superpowers/specs/2026-12-08-usage-estimated-cost-design.md`
- Check: `docs/ARCHITECTURE.md` (update only if any section references usage/migrations)

- [ ] **Step 1: Update `docs/SPEC.md` and mark spec `Status: implemented`**

- In `docs/SPEC.md`:
  - §1: remove `"and USD cost calculation"` from the out-of-scope sentence.
  - §3.1: update migration range to `0001` – `0014` and document `model_pricing` (`pricing_source`, columns, PK).
  - §4 / §6.2: document `estimated_cost_usd` & `unpriced_tokens` on `/usage/daily` and `/usage/breakdown`, plus `/api/v1/usage/pricing` (`GET`, `PUT`, `DELETE`) and `/api/v1/usage/pricing/sync` (`POST`).
  - §10: add entry for `2026-12-08-usage-estimated-cost-design.md`.
- In `docs/superpowers/specs/2026-12-08-usage-estimated-cost-design.md`:
  - Update `Status: proposed` → `Status: implemented` (and add an `Implementation deviations` section if anything differed).

- [ ] **Step 2: Run full verification suite**

Run:
- `pnpm -C web check`
- `pnpm -C web build`
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace -j 2`
Expected: Every command exits 0 with 0 errors and 0 warnings.

- [ ] **Step 3: Commit**

```bash
git add docs/SPEC.md docs/superpowers/specs/2026-12-08-usage-estimated-cost-design.md
git commit -m "docs: sync SPEC.md and mark estimated cost spec implemented"
```

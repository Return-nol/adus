# Plugins: codegraph Code Search Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An admin-toggled "Plugins" catalog whose first entry, codegraph, is downloaded (pinned + SHA-256 verified) into a persistent data dir and gives review agents `find_symbol` and `find_callers` tools backed by a per-review codegraph index.

**Architecture:** A new `adus-plugins` crate owns the catalog enum, the runtime status registry, the verified installer and the codegraph CLI runner. Postgres stores only `enabled`; install status lives in memory per process. The review engine starts a background index right after the clone, and the `Toolbox` exposes two extra read-only tools that wait briefly for the index, re-validate every path, redact, cache and cap output like the existing tools. An admin-only `/plugins` page in the Admin Panel menu toggles it.

**Tech Stack:** Rust (tokio, axum, sqlx, reqwest 0.13, sha2, new: `flate2`, `tar`, `rustix`), SvelteKit + shadcn-svelte, codegraph v1.6.7 (MIT, external binary).

**Spec:** `docs/superpowers/specs/2026-11-30-codegraph-plugin-design.md` (approved 2026-11-30). Read it before every task; it wins over this plan on conflict.

## Global Constraints

- **Before executing each task, invoke the `rust-best-practices` skill** (product owner's instruction, every task, including the web task). The web task additionally loads `svelte-code-writer` and `svelte-core-bestpractices` and reads `web/AGENTS.md` and `docs/DESIGN.md`.
- **Clean-room and no-assumption rule (verbatim from AGENTS.md):**
  1. **Kodus community code** (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. **Kodus enterprise code** (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. **Order of authority:** the task brief (or active unmerged change spec), then [docs/SPEC.md](docs/SPEC.md) (and [DESIGN.md](docs/DESIGN.md) for `web/`), then this file and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. **Openness:** every implementer report lists its assumptions under an `"Assumptions"` heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. **Reviewers** flag as **Important** any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing [docs/SPEC.md](docs/SPEC.md) updates when SDD completes.
  5. **Plans and prompts:** every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.
- codegraph is MIT and is called as an external program; its source may be read to learn its CLI contract, never copied.
- Branch: `feat/codegraph-plugin` off an up-to-date `main`. Commit per task; never push unless the user asks. Leave the user's unrelated working-tree changes (`.cargo/config.toml`, `web/src/lib/health.svelte.ts`) untouched and unstaged.
- Dev is Docker-free: tests use native Postgres `127.0.0.1:5432` / Redis `6379` from `.cargo/config.toml`. Docker only in Task 9's final gate (throwaway containers, never the user's compose stack).
- Always `cargo test ... -j 2`; `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all` clean at each commit; `pnpm -C web check` 0 errors for web changes.
- Zero `.unwrap()`/`.expect()` outside tests; `spawn_blocking` for filesystem work; never hold `std::sync` locks across `.await`; `thiserror` enums; runtime `sqlx::query`/`query_as` (no macros); `ApiError` + `ApiJson`/`ApiPath`/`ApiQuery`.
- **No new `dyn Trait`.** Test doubles are enum variants gated behind the `adus-plugins` cargo feature `test-support` (enabled only in other crates' `[dev-dependencies]`).
- Pinned values (from the spec and the v1.6.7 release `SHA256SUMS`, which is used only to seed these constants):
  - `CODEGRAPH_VERSION = "1.6.7"`
  - `codegraph-linux-x64.tar.gz` sha256 `55910bef8053997c5ffd0224e87d6543a498f0ad7ac320458fb33df662217a16`
  - `codegraph-linux-arm64.tar.gz` sha256 `bc1628a1c1aed58db08976fcbf7f297c9a166b6a112c09ca08c588549c4e4dec`
  - Download URL: `https://github.com/colbymchenry/codegraph/releases/download/v1.6.7/<asset>`; only Linux x64/arm64 download; other platforms need `ADUS_CODEGRAPH_BIN`.
- Limits: `DOWNLOAD_MAX_BYTES = 150 MiB`, `DOWNLOAD_TIMEOUT = 5 min`, `SMOKE_TIMEOUT = 10 s`, `CODEGRAPH_INDEX_TIMEOUT = 5 min`, `CODEGRAPH_COMMAND_TIMEOUT = 20 s`, `INDEX_WAIT = 30 s`, `find_symbol`: ≤ 10 definitions, ≤ 40 excerpt lines each; `find_callers`: ≤ 30 callers, ≤ 5 call-site lines each; both ≤ 8,000 chars with a `[... truncated: ...]` tail.
- codegraph child processes: cleared env (forward only `PATH`, and on Windows `SYSTEMROOT`/`WINDIR`), `HOME`/`XDG_*`/`TEMP`/`TMP`/`USERPROFILE` = a per-review scratch dir, `CODEGRAPH_TELEMETRY=0`, `DO_NOT_TRACK=1`, plus whatever Task 1 records to disable watch/daemon; `stdin` null; `kill_on_drop(true)`; on Unix its own process group, killed as a group on drop.

## Review Focus

1. **codegraph output naming a path outside the clone, a secret file, `.git` or `.codegraph`** — the entry is dropped, never shown (Task 6 test `code_index_drops_unsafe_paths`).
2. **Tool called while indexing is still running or after it failed/timed out** — waits ≤ `INDEX_WAIT`, then returns a non-error "index not ready, use grep" (or "index unavailable") message and the loop continues (Task 6 tests `find_symbol_waits_then_reports_not_ready`, `find_symbol_reports_unavailable_after_failure`).
3. **Interrupted, oversized or hash-mismatched download, or a tar entry escaping the staging dir** — status `failed`, no `<version>/` dir, staging removed, nothing executed (Task 3 tests).
4. **Admin toggles on twice, or a review triggers install while one runs** — exactly one install task; a review never retries a `failed` install (Task 5 tests `reconcile_single_flight`, `review_trigger_skips_failed`).
5. **Symbol names with regex metacharacters, empty or huge names** — empty → tool argument error; others are matched literally with word boundaries, no panic (Task 6 test `find_callers_matches_literal_names`).

---

### Task 1: codegraph v1.6.7 CLI contract (spike, no product code)

Resolves the spec's "Left to the builder" CLI facts before any code depends on them. **Downloading the release archives needs the user's explicit OK** (state file names, source `github.com/colbymchenry/codegraph/releases/tag/v1.6.7`, sizes ~56 MB win32-x64 zip and ~65 MB linux-x64 tar.gz). Put downloads in a fresh scratch directory outside the repo.

**Files:**
- Modify: `docs/superpowers/specs/2026-11-30-codegraph-plugin-design.md` (append "Appendix A: codegraph v1.6.7 CLI contract")
- Create: `crates/plugins/tests/fixtures/sample-repo/` (3–4 tiny Rust files: one struct, a function called from two places, one trait method)
- Create: `crates/plugins/tests/fixtures/codegraph/{version.txt,query_exact.json,query_fuzzy.json,callers.json,callers_none.json}` (verbatim outputs of v1.6.7 against `sample-repo`)

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1:** Verify the archive hashes match the pinned constants (`sha256sum`/`Get-FileHash`); list the linux-x64 archive (`tar -tzf`) and record: top-level layout, entrypoint relative path, whether it contains symlinks/hardlinks (and their targets), and executable bits needed.
- [ ] **Step 2:** Using the win32-x64 build on this host, run against a copy of `sample-repo` and record the exact command lines for: version (and its output format), headless full index with no prompts, symbol query with JSON output and kind/limit options, callers with JSON output. Save each JSON output verbatim into the fixtures.
- [ ] **Step 3:** Record where it writes the index and any config/cache (in-tree `.codegraph/`? `HOME`?), whether any command starts a detached daemon or file watcher, and the flag/env that prevents it; confirm `CODEGRAPH_TELEMETRY=0` / `DO_NOT_TRACK=1` stop telemetry; record whether caller JSON gives an end line or only a start line.
- [ ] **Step 4: Gate.** If no `--json` output exists for query or callers, or a daemon/watcher cannot be disabled, stop and report to the user before Task 2.
- [ ] **Step 5:** Commit: `git add docs/superpowers/specs/2026-11-30-codegraph-plugin-design.md crates/plugins/tests/fixtures && git commit -m "docs: record codegraph v1.6.7 CLI contract and fixtures"`.

### Task 2: `adus-plugins` crate, catalog, status, and data-dir config

**Files:**
- Create: `crates/plugins/Cargo.toml` (package `adus-plugins`, feature `test-support = []`), `crates/plugins/src/lib.rs`, `crates/plugins/src/catalog.rs`, `crates/plugins/src/status.rs`
- Modify: `Cargo.toml` (workspace member + `adus-plugins = { path = "crates/plugins" }`; add `flate2`, `tar`, `rustix` to `[workspace.dependencies]`), `crates/core/src/config.rs`

**Interfaces:**
- Produces: `adus_plugins::catalog::PluginId` (`enum { Codegraph }`, `Copy + Eq + Hash`), `PluginId::ALL: [PluginId; 1]`, `as_str(self) -> &'static str` (`"codegraph"`), `parse(&str) -> Option<PluginId>`, `name(self) -> &'static str` (`"codegraph"`), `description(self) -> &'static str` (one sentence: symbol and caller search for review agents; downloads ~65 MB from GitHub on first enable and uses ~300 MB on disk; set `ADUS_CODEGRAPH_BIN` for offline installs).
- Produces: `adus_plugins::status::PluginStatus` (`enum { NotInstalled, Installing, Ready { version: String }, Failed { reason: String } }`, `Clone + Debug + PartialEq`), `kind(&self) -> &'static str` (`not_installed|installing|ready|failed`).
- Produces: `Config.data_dir: PathBuf` (from `ADUS_DATA_DIR`, else `std::env::temp_dir().join("adus-data")`), `Config.data_dir_persistent: bool` (true when `ADUS_DATA_DIR` set), `Config.codegraph_bin: Option<PathBuf>` (from `ADUS_CODEGRAPH_BIN`, trimmed, empty = None).

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1: Failing tests.** In `config.rs` tests extend the existing `from_map` cases: `ADUS_DATA_DIR=/var/lib/adus` → `data_dir == "/var/lib/adus"`, `data_dir_persistent`; unset → ends with `adus-data`, not persistent; `ADUS_CODEGRAPH_BIN="  "` → `None`. Extend the `check` test: unset `ADUS_DATA_DIR` yields `Level::Warn` on var `"ADUS_DATA_DIR"` with message `"is not set; downloaded plugins are kept in a temporary directory and lost on restart"`. In `catalog.rs`: `parse(as_str(id)) == Some(id)` for every `ALL`, `parse("nope") == None`.
- [ ] **Step 2:** Run `cargo test -p adus-core -p adus-plugins -j 2` → FAIL (missing fields/crate).
- [ ] **Step 3:** Implement the crate skeleton, enums and config fields.
- [ ] **Step 4:** Run the same command → PASS; clippy + fmt clean.
- [ ] **Step 5:** Commit `feat(plugins): add plugin catalog crate and data dir config`.

### Task 3: Verified installer

**Files:**
- Create: `crates/plugins/src/install.rs`, `crates/plugins/src/codegraph/mod.rs`, `crates/plugins/src/codegraph/pin.rs`
- Test: `crates/plugins/tests/install.rs` (wiremock; archives built in-test with `tar` + `flate2`)

**Interfaces:**
- Produces: `codegraph::pin::{CODEGRAPH_VERSION: &str, Asset { name: &'static str, sha256_hex: &'static str, entrypoint: &'static str }, host_asset() -> Option<Asset>, asset_url(asset: &Asset) -> String}` — entrypoints per spec Appendix A.1: `codegraph-linux-x64/bin/codegraph` and `codegraph-linux-arm64/bin/codegraph` (a `sh` launcher next to the bundled `node`; the archives have no links, so link entries are always rejected as unexpected).
- Produces: `install::InstallRequest<'a> { http: &'a reqwest::Client, url: String, sha256_hex: &'a str, plugin_dir: &'a Path, version: &'a str, entrypoint: &'a str, max_bytes: u64, timeout: Duration }`.
- Produces: `install::install<F, Fut>(req: InstallRequest<'_>, smoke: F) -> Result<PathBuf, InstallError>` where `F: FnOnce(PathBuf) -> Fut`, `Fut: Future<Output = Result<String, String>>` (smoke gets the staged entrypoint path, returns the reported version). Returns the final entrypoint path `<plugin_dir>/<version>/<entrypoint>`.
- Produces: `install::installed_entrypoint(plugin_dir: &Path, version: &str, entrypoint: &str) -> Option<PathBuf>` (Some only when the completion marker `.adus-installed` exists), `install::cleanup(plugin_dir: &Path, keep_version: &str) -> std::io::Result<()>` (removes other version dirs, marker-less `<version>/`, and `.staging-*`).
- Produces: `install::InstallError` (`thiserror`): `Http(String)`, `TooLarge`, `HashMismatch`, `UnsafeArchive(String)`, `Smoke(String)`, `VersionMismatch { expected: String, found: String }`, `Io(String)`; `Display` text is operator-safe (no URLs with query strings, no env).

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1: Failing tests** (each asserts the returned error variant, that `<plugin_dir>/<version>` does not exist, and no `.staging-*` remains, unless stated):
  - `installs_verified_archive`: good archive + correct hash + smoke `Ok("1.6.7")` → `Ok(path)`, path exists, marker exists, `installed_entrypoint(...)` is `Some`.
  - `rejects_hash_mismatch` (smoke closure must not be called — assert via a flag).
  - `rejects_oversized_download` (`max_bytes` below body size → `TooLarge`).
  - `rejects_traversal_entry` (`../evil` entry → `UnsafeArchive`); `rejects_escaping_symlink` (symlink to `/etc/passwd` or `../../x` → `UnsafeArchive`).
  - `rejects_smoke_failure` and `rejects_version_mismatch` (smoke returns `Ok("1.6.6")`).
  - `http_error_is_reported` (404 → `Http`).
  - `cleanup_keeps_only_current_version`: dirs `1.6.6/`, `1.6.7/` (with marker), `1.6.7-broken` style marker-less dir, `.staging-x/` → only `1.6.7/` remains.
- [ ] **Step 2:** `cargo test -p adus-plugins --test install -j 2` → FAIL.
- [ ] **Step 3:** Implement. Own `reqwest::Client` passed by caller must follow redirects (GitHub → objects host); download by `response.chunk()` into a temp file inside `<plugin_dir>/.staging-<uuid>/`, hashing incrementally and aborting past `max_bytes`; compare hex digest before extracting; extract with `spawn_blocking`, rejecting absolute/`..` paths and link entries whose target is absolute or resolves outside the staging dir; set exec bits from the archive; run `smoke`; write the marker last; `rename` staging → `<version>/`; on any error remove staging.
- [ ] **Step 4:** Run → PASS; clippy + fmt.
- [ ] **Step 5:** Commit `feat(plugins): download and verify pinned codegraph releases`.

### Task 4: codegraph runner and backend enum

**Files:**
- Create: `crates/plugins/src/codegraph/runner.rs`, `crates/plugins/src/codegraph/json.rs`, `crates/plugins/src/backend.rs`
- Test: unit tests in `json.rs` (fixtures from Task 1), `runner.rs` (env builder); `crates/plugins/tests/runner_real.rs` (`#[ignore]`, runs only when `ADUS_TEST_CODEGRAPH_BIN` is set)

**Interfaces:**
- Produces: `codegraph::CodegraphBin { program: PathBuf, version: String }` (`Clone`), `CodegraphBin::probe(program: PathBuf) -> Result<CodegraphBin, RunError>` (runs the Task 1 version command under `SMOKE_TIMEOUT`, parses the version), `index(&self, root: &Path, scratch: &Path, timeout: Duration) -> Result<(), RunError>`, `query(&self, root: &Path, scratch: &Path, name: &str, limit: usize) -> Result<Vec<SymbolHit>, RunError>`, `callers(&self, root: &Path, scratch: &Path, name: &str) -> Result<Vec<CallerHit>, RunError>`.
- Produces: `SymbolHit { name: String, kind: String, path: String, start_line: u32, end_line: u32, signature: Option<String> }`, `CallerHit { name: String, kind: String, path: String, start_line: u32, lines: Vec<u32> }` (paths relative to the root, `/`-separated; fields mapped from Appendix A.3/A.4 JSON with `serde` renames; unknown fields ignored). Commands, verbatim from spec Appendix A.2: probe = `version` (stdout trimmed is the version); index = `init -y <root>` then `status --json <root>`, success only when `initialized == true` and `index.state == "complete"`; query = `query --json --limit <n> [--kind <k>] -p <root> -- <name>`, then drop `file`/`import` kinds; callers = `callers --json -p <root> [--file <path>] -- <name>`, keep only rows whose `relationships` contain `"calls"`, and stdout not starting with `{` (unknown symbol, `callers_not_found.txt`) = empty result. Never run codegraph without a subcommand.
- Produces: `RunError` (`Spawn(String)`, `TimedOut`, `Failed { code: Option<i32>, stderr_excerpt: String }`, `Parse(String)`).
- Produces: `backend::CodeIndexBackend` enum `{ Codegraph(CodegraphBin), #[cfg(feature = "test-support")] Canned(Canned) }` with the same three async methods; `Canned { symbols: Vec<SymbolHit>, callers: Vec<CallerHit>, index_delay: Duration, index_result: Result<(), String> }` (feature-gated, `pub`).
- Produces: `pub(crate) fn child_env(scratch: &Path) -> Vec<(OsString, OsString)>` — the cleared environment from Global Constraints plus spec Appendix A.6 verbatim (`CODEGRAPH_NO_DAEMON=1`, `CODEGRAPH_NO_UPDATE_CHECK=1`, `CODEGRAPH_FORCE_WATCH=1`, `CODEGRAPH_NO_WATCHDOG=1`, `CODEGRAPH_DIR=.codegraph`, `CODEGRAPH_ASCII=1`, `NO_COLOR=1`; never `CODEGRAPH_NO_WATCH`); `PATH` is forwarded so `git` is found; on Windows also `APPDATA`/`LOCALAPPDATA` under scratch. `scratch` must lie outside the clone (codegraph refuses to index a parent of `HOME`).

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1: Failing tests:** `parses_query_fixture` (exact fields from `query_exact.json`; `query_fuzzy.json` drops `file`/`import` kinds), `parses_callers_fixture` (import-only rows dropped, `lines` kept), `parses_empty_callers`, `callers_not_found_is_empty` (`callers_not_found.txt`), `parses_status_complete` / `status_incomplete_is_error`, `rejects_malformed_json` (→ `RunError::Parse`), `name_goes_after_double_dash` (argv for name `-x` ends with `--`, `-x`), `child_env_is_cleared` (contains `CODEGRAPH_TELEMETRY=0`, `DO_NOT_TRACK=1`, `HOME=<scratch>`; contains no `DATABASE_URL`/`ADUS_SECRET_KEY` even when they are set in the test process env).
- [ ] **Step 2:** `cargo test -p adus-plugins -j 2` → FAIL.
- [ ] **Step 3:** Implement with `tokio::process::Command` (`env_clear`, `child_env`, `current_dir(root)`, `kill_on_drop`, Unix `process_group(0)` plus a drop guard that kills the group via `rustix`); stdout read capped at 4 MiB; stderr excerpt ≤ 500 chars and passed through no secret-bearing context.
- [ ] **Step 4:** Run → PASS. With the Task 1 Windows build available, also run `ADUS_TEST_CODEGRAPH_BIN=<path> cargo test -p adus-plugins --test runner_real -j 2 -- --ignored` → PASS (index + query + callers on `sample-repo` copied to a temp dir).
- [ ] **Step 5:** Commit `feat(plugins): run codegraph with a cleared environment`.

### Task 5: Plugin registry and reconcile

**Files:**
- Create: `crates/plugins/src/registry.rs`
- Test: unit tests in `registry.rs` using the `test-support` installer variant

**Interfaces:**
- Consumes: Task 3 `install`, `installed_entrypoint`, `cleanup`; Task 4 `CodegraphBin::probe`, `CodeIndexBackend`.
- Produces: `registry::RegistryConfig { data_dir: PathBuf, codegraph_bin: Option<PathBuf>, http: reqwest::Client }`; `registry::Trigger { Startup, Toggle, Review }`.
- Produces: `registry::PluginRegistry` (`Clone`, `Arc` inside, status behind `std::sync::RwLock` never held across `.await`): `new(cfg: RegistryConfig) -> Self`, `disabled() -> Self` (always `NotInstalled`, never installs; for tests and `doctor`), `status(&self, id: PluginId) -> PluginStatus`, `reconcile(&self, id: PluginId, enabled: bool, trigger: Trigger)` (non-blocking; spawns at most one install task per plugin), `codegraph_for_review(&self, enabled: bool) -> Option<CodeIndexBackend>` (returns `Some` only when `enabled` and `Ready`; when `enabled` and `NotInstalled`, calls `reconcile(.., Trigger::Review)` and returns `None`).
- Structure: the registry is plugin-agnostic and routes each plugin's install with `match id` into that plugin's own module: `codegraph::provision(cfg: &RegistryConfig) -> Result<CodeIndexBackend, String>` (in `crates/plugins/src/codegraph/mod.rs`) holds every codegraph-specific rule below, so a future plugin adds its own `provision()` and one match arm.
- Rules: `Startup`/`Toggle` retry a `Failed` plugin; `Review` never does. With `codegraph_bin` set: no download; `probe` it; version must equal `CODEGRAPH_VERSION` else `Failed { reason: "version mismatch: expected 1.6.7, found X" }`. Without it: `installed_entrypoint` → `probe` → `Ready`, else `host_asset()` → `install` (smoke = `probe`), else `Failed { reason: "no codegraph download for this platform; set ADUS_CODEGRAPH_BIN" }`. Startup runs `cleanup` first. Plugin dir: `<data_dir>/plugins/codegraph`.
- Test double: `#[cfg(feature = "test-support")]` constructor `PluginRegistry::with_fake_installer(results: Vec<Result<CodeIndexBackend, String>>, delay: Duration)` that counts install attempts.

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1: Failing tests:** `reconcile_single_flight` (two `Toggle` reconciles during a slow fake install → 1 attempt, status `Installing` then `Ready`), `review_trigger_skips_failed` (after a failed install, `codegraph_for_review(true)` → `None` and attempts unchanged; a later `Toggle` retries), `disabled_plugin_not_offered` (`Ready` but `enabled=false` → `None`), `review_trigger_installs_when_missing`, `override_version_mismatch_fails` (fake probe reporting `1.6.6`).
- [ ] **Step 2:** `cargo test -p adus-plugins --features test-support -j 2` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run → PASS.
- [ ] **Step 5:** Commit `feat(plugins): reconcile plugin installs per process`.

### Task 6: Code index and the two review tools

**Files:**
- Create: `crates/review/src/code_index.rs`
- Modify: `crates/review/Cargo.toml` (`adus-plugins`; dev-dep with `test-support`), `crates/review/src/lib.rs`, `crates/review/src/tools.rs`, `crates/review/src/workspace.rs:289-312` (treat `.codegraph` like `.git`: `is_git_dir_name` → hidden-dir check covering both; also the `.git` skip at `workspace.rs:925`)

**Interfaces:**
- Consumes: `CodeIndexBackend`, `SymbolHit`, `CallerHit`.
- Produces: `code_index::IndexState { Indexing, Ready, Unavailable(String) }`; `CodeIndex::start_with(backend: CodeIndexBackend, workspace: Arc<RepoWorkspace>, timeout: Duration, wait: Duration) -> Arc<CodeIndex>` (creates its scratch `TempDir`, spawns the index task, aborts it on drop; tools wait up to `wait` for readiness) and `CodeIndex::start(backend, workspace, timeout)` = `start_with(.., INDEX_WAIT)`; `CodeIndex::state(&self) -> IndexState`. An index failure or timeout is logged at debug with the reason and becomes `Unavailable(reason)`; it never fails the review.
- Produces: `Toolbox::with_code_index(self, index: Arc<CodeIndex>) -> Toolbox`, `Toolbox::has_code_index(&self) -> bool`; `read_only_tool_defs()` returns the existing four, plus `find_symbol` and `find_callers` (in that order) when `has_code_index()`; `execute_read_only` dispatches the two new names.
- Tool arguments: `find_symbol { name: string (required), kind?: string, path?: string }`, `find_callers { name: string (required), path?: string }`. Descriptions state the caps, that matches are exact-name first, and (for `find_callers`) that only calls the index resolved are listed, dynamic dispatch may be missed, and `grep` is the fallback.
- Output: same header/row style as existing tools; not-ready text `"The code index is still being built; use grep or find_files for now."`; unavailable text `"The code index is unavailable for this review; use grep."` — both `is_error: false`.

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1: Failing tests** (in `tools.rs` tests, `Canned` backend over `RepoWorkspace::from_files`):
  - `defs_include_index_tools_only_with_index` (4 defs without, 6 with).
  - `find_symbol_lists_exact_matches_first` (canned fuzzy order `toolbox`, `toolbox`, `Toolbox` → `Toolbox` first) and shows a source excerpt read from the workspace capped at 40 lines.
  - `find_callers_lists_call_lines` (canned caller with `lines: [6, 9]` → both shown with the line text read from the workspace; more than 5 lines → first 5 plus a count).
  - `find_callers_matches_literal_names` (names `-x`, `a.b(` and `x|y` reach the backend unchanged; empty or whitespace name → argument error).
  - `code_index_drops_unsafe_paths` (hits on `../x.rs`, `.env`, `.git/config`, `.codegraph/db` are omitted).
  - `find_symbol_waits_then_reports_not_ready` (index delay > wait; use a small wait via a test constructor parameter) and `find_symbol_reports_unavailable_after_failure`.
  - `index_output_is_redacted_and_cached` (excerpt containing a token shape → `[REDACTED]`; second identical call is a cache hit).
  - Extend the existing secret-path tests: `.codegraph` hidden from `list_dir`, `grep`, `find_files`, and `resolve`.
- [ ] **Step 2:** `cargo test -p adus-review -j 2 tools` → FAIL.
- [ ] **Step 3:** Implement: new `CacheKey` variants; results re-resolved via `RepoWorkspace::resolve` and filtered with `is_secret_path`; excerpts and call-site line text read in `spawn_blocking` (no range scan: codegraph's `lines` give the call sites, spec Appendix A.4); the `CodeIndex` scratch `TempDir` lives in the system temp dir, never inside the clone; `redact_secrets` before caching; char caps with truncation tail.
- [ ] **Step 4:** `cargo test -p adus-review -j 2` → PASS (whole crate, existing tests unchanged).
- [ ] **Step 5:** Commit `feat(review): add find_symbol and find_callers backed by codegraph`.

### Task 7: Engine wiring, prompts, DB, API, doctor, startup

**Files:**
- Create: `migrations/0011_plugins.sql`, `crates/db/src/plugins.rs`, `crates/server/src/api/plugins.rs`, `crates/server/tests/plugins.rs`
- Modify: `crates/db/src/lib.rs`, `crates/review/src/engine.rs` (struct field; after `engine.rs:791` start the index), `crates/review/src/prompt.rs:170`, `crates/review/src/verifier.rs:796`, `crates/review/src/rules_evidence.rs:498`, `crates/server/Cargo.toml`, `crates/server/src/state.rs`, `crates/server/src/api/mod.rs`, `crates/server/src/doctor.rs`, `crates/adus/Cargo.toml`, `crates/adus/src/main.rs`, every `Engine {` / `AppState {` constructor (`crates/adus/src/worker.rs`, `crates/adus/tests/worker.rs`, `crates/review/src/{command,learn,threads}.rs`, `crates/review/tests/common/mod.rs`, server test common)

**Interfaces:**
- Migration: `CREATE TABLE plugins (id text PRIMARY KEY, enabled boolean NOT NULL DEFAULT false, updated_at timestamptz NOT NULL DEFAULT now()); INSERT INTO plugins (id) VALUES ('codegraph');`
- Produces: `adus_db::plugins::{PluginRow { id: String, enabled: bool, updated_at: DateTime<Utc> }, list(&PgPool) -> Result<Vec<PluginRow>>, is_enabled(&PgPool, id: &str) -> Result<bool> /* missing row = false */, set_enabled(&PgPool, id: &str, enabled: bool) -> Result<Option<PluginRow>>}`.
- Produces: `Engine.plugins: PluginRegistry`; `AppState.plugins: PluginRegistry`; `pub const CODEGRAPH_INDEX_TIMEOUT: Duration` in `engine.rs` with `const _: () = assert!(CODEGRAPH_INDEX_TIMEOUT.as_secs() < REVIEW_TIMEOUT.as_secs());`.
- API: `GET /api/v1/plugins` (`AdminUser`) → `[PluginJson]`; `PUT /api/v1/plugins/{id}` (`AdminUser`, `ApiJson<{ enabled: bool }>`) → `PluginJson`; unknown id → `404 not_found`. `PluginJson { id, name, description, enabled, status /* kind() */, version: Option<String>, error: Option<String> }`.
- Doctor: when codegraph is enabled, one `Group::Integrations` check: `Ready` → ok `"codegraph: 1.6.7"`; otherwise `Status::Warn` named `"codegraph"` with impact `"Review agents run without find_symbol / find_callers"` and fix text depending on state (installing: wait; failed: the reason + toggle off/on or set `ADUS_CODEGRAPH_BIN`).
- Startup (`serve`): on Linux, first thing set the process non-dumpable with `rustix::process::set_dumpable_behavior(DumpableBehavior::NotDumpable)` (log a warning on error); build the registry in `build_state` from `Config` with its own `reqwest::Client` (`https_only(true)`, `redirect::Policy::limited(5)` because GitHub release downloads redirect; `AppState.http` disallows redirects and must not be reused); after migrations, `reconcile(Codegraph, is_enabled, Startup)`. `doctor` CLI uses `PluginRegistry::disabled()` plus the DB flag (reports "not checked from CLI" as ok-skip — do not install from `doctor`).
- Engine: once per review read `plugins::is_enabled` (DB error → treat as disabled, log debug); after the workspace exists and `codegraph_for_review(enabled)` is `Some`, `Toolbox::with_code_index(CodeIndex::start(backend, workspace, CODEGRAPH_INDEX_TIMEOUT))`.
- Prompts: when the toolbox has the index, the three "You can read the repository…" sentences list `find_symbol` and `find_callers` too and add: `"Prefer find_symbol and find_callers to locate definitions and call sites; use grep for strings, config keys, SQL and other text."`

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1: Failing tests:**
  - `crates/db` `#[sqlx::test(migrations = "../../migrations")]`: `set_enabled` round-trip; unknown id → `None`; `is_enabled` false by default.
  - `crates/server/tests/plugins.rs`: non-admin `GET`/`PUT` → 403; admin `GET` lists codegraph `enabled=false, status="not_installed"`; `PUT {enabled:true}` → `enabled=true` and status `installing` or `ready` (fake registry); `PUT /plugins/nope` → 404 `not_found`; bad body → 422 via `ApiJson`.
  - `crates/review` engine test (existing review test harness + `Canned` registry Ready + enabled): the Finder's first offered tool list contains `find_symbol`; with plugin disabled it does not; prompt text contains the guidance line only when offered.
  - Doctor unit test: enabled + `Failed{reason}` → one `Warn` check named `codegraph` containing the reason.
- [ ] **Step 2:** `cargo test --workspace -j 2` → new tests FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test --workspace -j 2` → PASS; clippy + fmt.
- [ ] **Step 5:** Commit `feat: wire codegraph plugin into reviews, API, doctor and startup`.

### Task 8: Plugins page in the Admin Panel

**Files:**
- Create: `web/src/routes/(app)/plugins/+page.ts`, `web/src/routes/(app)/plugins/+page.svelte`, `web/src/lib/components/plugins/types.ts`
- Modify: `web/src/lib/components/top-bar.svelte` (`adminLinks`: add `{ label: 'Plugins', href: '/plugins', description: 'Optional add-ons for review agents', icon: RiPlugLine }` after Settings)

**Interfaces:**
- Consumes: Task 7 API. `type Plugin = { id: string; name: string; description: string; enabled: boolean; status: 'not_installed' | 'installing' | 'ready' | 'failed'; version: string | null; error: string | null }`.
- Loader: `requireAdmin(parent, 'Plugins are for admins only.')`, `depends(PAGE_DATA)`, `get<Plugin[]>(fetch, '/plugins')`.
- Page: built with the shapes in web/AGENTS.md › "Building a Dashboard Page" and `#lib/components/ui` (`switch`, `badge`, `card`); one row per plugin: name, description, `Switch` (PUT `/plugins/{id}` with `{ enabled }`, `toastError` on failure, row reverts), status badge (`ready` shows version; `failed` shows `error`). While any row is `installing`, refetch every 2 s; stop when none is (interval cleared in the `$effect` cleanup).

- [ ] **Step 0:** invoke `rust-best-practices`, then `svelte-code-writer` and `svelte-core-bestpractices`; read `web/AGENTS.md` and `docs/DESIGN.md`.
- [ ] **Step 1:** Implement (no browser automation, per AGENTS.md).
- [ ] **Step 2:** `pnpm -C web check` → 0 errors; `pnpm -C web fmt:check` clean (CI runs it); `pnpm -C web build` succeeds.
- [ ] **Step 3:** Verify against a running `cargo run -p adus` with `curl` (admin cookie): `GET /api/v1/plugins` and `PUT /api/v1/plugins/codegraph`; report that UI was checked by `check` + code inspection + curl only.
- [ ] **Step 4:** Commit `feat(web): add Plugins page to the Admin Panel`.

### Task 9: Image, compose and Linux final gate

**Files:**
- Modify: `Dockerfile` (runtime stage: create `/var/lib/adus` owned by `adus`, `ENV ADUS_DATA_DIR=/var/lib/adus`), `docker-compose.yml` (`adusdata:/var/lib/adus` on the adus service + top-level volume), `.env.example` (commented `# ADUS_CODEGRAPH_BIN=` with a one-line explanation)

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1:** Make the edits.
- [ ] **Step 2: Linux gate (throwaway containers only).** Run the workspace tests in a `rust:1-trixie` container against throwaway Postgres/Redis (own network/volume names, never the user's stack): `cargo test --workspace -j 2` and `cargo test -p adus-plugins --features test-support -j 2` → PASS (covers Unix-only process-group and symlink code).
- [ ] **Step 2b:** If `codegraph version` fails in the runtime image for a missing library (Appendix A.1 flags `libstdc++6`), add it to the runtime `apt-get install` line.
- [ ] **Step 3: Image gate** (needs the user's OK for the ~65 MB download inside the container): build the image, run it with throwaway Postgres/Redis, enable codegraph via `PUT`, and confirm `GET /api/v1/plugins` reaches `ready` with version `1.6.7`; confirm `docker exec <c> sh -c 'cat /proc/1/environ'` as the `adus` user fails with permission denied (non-dumpable). Remove everything afterwards.
- [ ] **Step 4:** Commit `build: persist plugin downloads in a data volume`.

### Task 10: Sync `docs/SPEC.md` (and `docs/ARCHITECTURE.md`) and mark spec implemented

**Files:**
- Modify: `docs/SPEC.md` (§2.1 crate layout + `adus-plugins`; §3.1 schema `0011`; §4.1/§4.3 plugins API and admin-only; §8.3 tools `find_symbol`/`find_callers`, `.codegraph` hidden; §8.4 index start + `CODEGRAPH_INDEX_TIMEOUT`; env vars `ADUS_DATA_DIR`, `ADUS_CODEGRAPH_BIN`; non-dumpable process; §10 entry), `docs/ARCHITECTURE.md` (crate topology + dependency edges, review flow diagram with background index, timeout hierarchy note), `AGENTS.md` (Layout: `crates/plugins`, migrations `0001..0011`, dependency line; nothing else), `docs/superpowers/specs/2026-11-30-codegraph-plugin-design.md` (`Status: implemented`)

- [ ] **Step 0:** invoke `rust-best-practices`.
- [ ] **Step 1:** Update the docs to match the code as built (including Task 1 Appendix facts).
- [ ] **Step 2:** `cargo test --workspace -j 2`, clippy, fmt, `pnpm -C web check` all green one last time.
- [ ] **Step 3:** Commit `docs: sync SPEC and ARCHITECTURE for the codegraph plugin`.

# Plugins: codegraph code search for review agents — Design

Status: approved (2026-11-30)
Date: 2026-11-30

## 1. Intent

Review agents explore code outside the diff with four text tools (`read_file`, `grep`, `list_dir`, `find_files`, SPEC §8.3). Traces show most `grep` calls are really symbol lookups done by regex (`func .*Exists\(`, `GetCache\(`, `AddTask|GetHash\(`, `RunMigrations`); one 8-file PR took 27 Finder steps with 30 greps and 59 reads. We want agents to ask structural questions directly — "where is X defined", "who calls X" — so they find relevant code outside the diff with fewer, more accurate steps.

[codegraph](https://github.com/colbymchenry/codegraph) (MIT) builds a tree-sitter symbol/call graph of a checkout (35+ languages, including Rust, TS, Go, Java, C#) and answers those questions from a CLI with JSON output. Adus integrates it as an **optional, admin-toggled plugin**: turning it on downloads a pinned codegraph build into persistent storage; reviews then index each clone and give agents two extra tools.

"Plugins" is the working name for a **fixed, built-in catalog** of optional add-ons that Adus knows how to install and use. Users cannot install their own. codegraph is the only entry today; a later "post-review" add-on (e.g. one that modifies review output) would be added as a new catalog entry with its own code once a real use case exists.

## 2. Goals, non-goals, anti-goals

**Goals**
- An admin can turn codegraph on or off from the web settings page and see its install status (not installed / installing / ready / failed with a reason).
- When on and ready, every review with a clone indexes it in the background and agents get `find_symbol` and `find_references`.
- When off, not installed, or failing, reviews behave exactly as today.
- Works offline when an operator supplies the binary themselves.

**Non-goals (for now)**
- A generic plugin framework with pre-/post-review hook traits.
- User-installable or third-party plugins; a generic MCP client.
- Injecting a precomputed "blast radius" of changed symbols into prompts.
- Caching indexes across reviews (every review indexes its own fresh clone).
- Reducing input tokens in general (discussed separately, parked).

**Anti-goals (failure even if it "works")**
- Running unverified downloaded code: any binary that does not match the SHA-256 pinned in Adus source is never executed.
- codegraph seeing secrets or the PAT by accident: it runs with a cleared environment, telemetry off, never receives credentials, and cannot read Adus's environment through `/proc` (§5.4).
- Tool output bypassing `RepoPath` / `redact_secrets` / size caps, or exposing `.codegraph/` index files through the existing tools.
- A slow or broken codegraph making reviews slower or failing them: it may only add capability, never block the review.

## 3. Constraints

- AGENTS.md rules apply in full: zero `.unwrap()`/`.expect()` outside tests, `spawn_blocking` for filesystem work, typed serde structs, `ApiError` + `ApiJson`/`ApiPath`/`ApiQuery`, `#lib/...` and DESIGN.md in `web/`, no redundant tests.
- **No new `dyn Trait` seam.** `dyn` is reserved for the six seams in AGENTS.md. The codegraph runner is a concrete type; tests swap it via a closed enum or generic (builder's choice). If the builder finds a seam unavoidable, raise it instead of adding one.
- Timeout hierarchy stays intact (`REVIEW_TIMEOUT` 20 min, `SPECIALISTS_REVIEW_TIMEOUT` 30 min, `JOB_TIMEOUT` 33 min). Indexing has its own cap well inside the review budget.
- Deployment is one `adus serve` container (server + worker loop) plus Postgres/Redis — a single pod today; any future separate workers would run on their own VPS; the runtime image is `debian:trixie-slim` running as uid 10001 with no persistent volume today.
- Every new LLM-visible tool result is traced by the existing agent loop; nothing new calls `ChatService::chat`.
- Clean-room rule (AGENTS.md) applies to every plan and subagent prompt. codegraph is MIT and not Kodus; it is invoked as an external program, not ported.

## 4. Approaches considered

| | Approach | Trade-off | Outcome |
|---|---|---|---|
| A | **Fixed built-in plugin catalog**; codegraph downloaded on toggle into a data volume; codegraph wired directly into review code | Some per-plugin code; no speculative hook API | **Chosen** |
| B | Generic plugin framework (pre-review / tools / post-review hook trait) with codegraph as first plugin | Extensible now, but the post-review hook shape would be guessed with no real example; adds a 7th `dyn` seam | Rejected |
| C | Bake codegraph into the image behind a setting | Simplest, works offline; ~65 MB for every install or a second image variant; no Plugins page | Rejected |

Also rejected earlier: a generic **MCP client** (arbitrary admin-configured processes see private source, no redaction or size control, new seam), using codegraph's Rust **kernel as a library** (it is an unpublished napi `cdylib` doing per-file extraction only; graph, resolution and search are TypeScript), and building **native tree-sitter symbol search** in Adus (large build, per-language grammar upkeep).

## 5. Design (decided)

### 5.1 Catalog and persistence

- A closed Rust enum lists the catalog (today: `Codegraph`). Each entry has an id (`"codegraph"`), display name, and description.
- Postgres stores only the admin's intent: new migration `0011` adds a `plugins` table (`id text PRIMARY KEY`, `enabled boolean NOT NULL DEFAULT false`, `updated_at timestamptz`), one row per catalog entry.
- **Install status is runtime state, not DB state**, because the files live on one host's disk. Each `adus serve` process keeps an in-memory status per plugin (`not_installed | installing | ready | failed{reason}`) derived from its filesystem and its installer task.
- **Deployment shape (product owner):** today Adus runs as a single container. If separate workers are ever deployed, each runs on its own VPS with its own data directory; there is no shared plugin volume to coordinate.
- **Reconcile (my call):** no messaging between processes. Each process reconciles at three moments: at startup, after it handles a `PUT`, and when one of its workers starts a review and reads `enabled = true` while the plugin is not `ready` locally. In that last case it starts the install in the background and runs *that* review without codegraph. This keeps a future worker on another VPS correct without extra machinery. `GET /plugins` reports the answering process's status. Installs go into a unique staging dir and are atomically renamed into `<version>/`, so a crash mid-install never leaves a half-written install that looks complete (§5.3).

### 5.2 Storage

- New env var **`ADUS_DATA_DIR`**: persistent directory for Adus-managed files. The Docker image sets it to `/var/lib/adus` (created, owned by uid 10001); `docker-compose.yml` adds an `adusdata` volume there.
- Plugins install under `<ADUS_DATA_DIR>/plugins/codegraph/<version>/`. Other versions' directories are removed on startup.
- When `ADUS_DATA_DIR` is unset (local dev), Adus uses `<temp>/adus-data`; `adus doctor` / `check-config` warns that it is not persistent.

### 5.3 Install (download) flow

- Triggered when an admin turns codegraph on (and at startup reconcile). Runs as a background task; the API returns immediately with `installing`.
- The codegraph **version and the SHA-256 of each supported release asset are constants in Adus source** (initially v1.6.7). Upgrading codegraph = an Adus release that bumps those constants. The `SHA256SUMS` file from the release is not trusted for verification.
- Supported download targets: `linux-x64`, `linux-arm64` (`.tar.gz`). Other platforms (Windows/macOS dev) use `ADUS_CODEGRAPH_BIN` only.
- Download from the GitHub release asset URL over HTTPS with a size cap and timeout; verify SHA-256 of the archive before extracting; extract into a unique staging dir with path-traversal and symlink-escape checks; run `codegraph version` (cleared env) from the staging dir as a smoke test; write a completion marker file last; atomically rename into `<version>/`; status → `ready` or `failed{reason}`.
- **What the hash protects (my call):** the pinned SHA-256 covers the downloaded archive only. Once an install passes the hash check and smoke test and carries the completion marker, its extracted directory is trusted at later startups (no re-hashing). A `<version>/` dir without the marker is deleted and reinstalled. Reason: anything able to write to the data volume already runs as the Adus user, so re-hashing extracted files would not stop it.
- **`ADUS_CODEGRAPH_BIN`** (optional): path to an operator-provided codegraph executable. When set, Adus never downloads; toggling on uses that binary. It is exempt from hashing (the operator vouches for it), but `codegraph version` must report exactly the pinned version, because tool output parsing depends on it; a mismatch → `failed{"version mismatch: expected X, found Y"}`. This is the offline / air-gapped path.
- **No background daemon:** codegraph must run as plain child processes that exit when done. If the pinned version starts a detached daemon (v1.4.1 was seen writing `daemon.pid`) and it cannot be disabled by flag or env, the builder raises it before building around it, since `kill_on_drop` cannot stop a detached process.
- Turning the plugin off stops using it; installed files stay on disk.

### 5.4 Per-review indexing

- Only when the plugin is enabled and `ready`, and the review has a clone (not the diff-only fallback).
- Right after the clone is ready, a background task runs a headless codegraph index (`init`/`index` without prompts) over the clone root, concurrently with the rest of the review.
- The process runs with a cleared environment like `GitCliCloner` (PATH and platform basics only), `CODEGRAPH_TELEMETRY=0`, `DO_NOT_TRACK=1`, `HOME` (and equivalents) pointed at a per-review scratch dir, file watcher/auto-sync off, `kill_on_drop`, and an index time cap (**`CODEGRAPH_INDEX_TIMEOUT`**, proposed 5 min).
- **Threat model (decided by the product owner):** the pinned, hash-verified codegraph is a *trusted binary*, like `git`, which already parses untrusted repositories as the same user. The design prevents accidental leaks; it does not sandbox codegraph against a repository crafted to exploit its parsers (no separate user, network namespace, or seccomp). One cheap hardening step: on Linux, `adus serve` marks its own process non-dumpable at startup (`PR_SET_DUMPABLE = 0`), so same-uid children (codegraph, git) cannot read its `/proc/<pid>/environ` or memory, which hold `ADUS_SECRET_KEY` and the database URL. Prefer a safe wrapper crate (e.g. `rustix`) over a raw `unsafe` `libc` call; no-op on other platforms.
- The index lives with the workspace and is deleted with it (RAII). If codegraph writes `.codegraph/` inside the clone, that directory is treated like `.git`: hidden from `read_file`, `grep`, `list_dir`, `find_files` and from `RepoWorkspace::resolve`. Indexing happens after the `MAX_WORKSPACE_BYTES` check and does not count toward it.
- Index failure or timeout is logged (debug + review log), never fails the review; the new tools then answer "index unavailable, use grep".

### 5.5 Agent tools

Two new read-only tools, added to the same `ToolCall` closed enum and `read_only_defs()` list, offered wherever the four existing read-only tools are offered (Finder, Verifier, rules evidence), **only when codegraph is enabled and ready** for that review:

- **`find_symbol`** — input: symbol name (optional kind / path filter). Output: matching definitions with path, line range, kind, signature, and a capped source excerpt. codegraph's `query` is fuzzy and may rank other symbols above an exact match (seen with v1.4.1: two `toolbox()` functions above the `Toolbox` struct), so Adus lists exact-name matches first, then other matches.
- **`find_callers`** (my call; renamed from `find_references`) — input: function/method name (optional path to disambiguate). codegraph's `callers` returns only the calling functions (name, kind, path, start line) and covers calls, not type uses or imports. Adus scans each caller's line range in the clone for the name (word-boundary match) and lists the call-site lines it finds under each caller, falling back to the caller's start line when none match. The tool description says plainly that it covers direct calls the index resolved, so dynamic dispatch may be missed and `grep` remains the fallback.

Rules for both:
- If indexing is still running, the call waits up to a short cap (proposed 30 s) for it, then returns "index not ready, use grep" (not an error that ends the loop).
- Every path in the output is re-validated through `RepoWorkspace::resolve`; results pointing at secret files, `.git`, or `.codegraph` are dropped.
- Output goes through `redact_secrets` before caching (`run_cached`), uses the shared `ToolCache`, and has size caps in line with existing tools (≤ 8,000 chars; entry caps documented in the tool description, with a `[... truncated: ...]` tail).
- A `CoverageLedger` credit is **not** given for `find_symbol` excerpts (only `read_file` credits coverage), unless the builder finds it trivially consistent with §8.4.
- Finder/Verifier prompts get one line of guidance: prefer `find_symbol` / `find_references` for definitions and call sites; use `grep` for strings, config keys, SQL and text.

### 5.6 API

- `GET /api/v1/plugins` (admin, like the rest of the Admin Panel): list of `{id, name, description, enabled, status, version, error}`; `version` is the pinned or detected version; `error` is a short operator-safe reason (no URLs with tokens, no env dumps).
- `PUT /api/v1/plugins/{id}` (admin): `{enabled: bool}`; unknown id → `404 not_found`; enabling starts install if needed; returns the updated entry.
- `adus doctor` / `/api/v1/admin/doctor` adds a codegraph check when enabled (installed, version, smoke test).

### 5.7 Web

- A **Plugins** page of its own at `/plugins` (`web/src/routes/(app)/plugins`), listed in the top bar's **Admin Panel** menu (`adminLinks` in `web/src/lib/components/top-bar.svelte`) next to Settings, Users and System status, admin-only via `requireAdmin` (product owner's call). It follows web/AGENTS.md and DESIGN.md: one row per catalog entry with name, description, an on/off switch, and a status badge with the failure reason. While `installing`, the page polls the list until it settles.
- The codegraph row says it downloads ~65 MB from GitHub on first enable and mentions `ADUS_CODEGRAPH_BIN` for offline installs.

### 5.8 Docs

- SPEC.md: new schema/migration, env vars, API endpoints, tool contracts (§8.3), indexing in the pipeline (§8.4), settings UI. ARCHITECTURE.md: plugin catalog, install task, per-review indexing in the review flow diagram.
- `.env.example` and `docker-compose.yml`: `ADUS_DATA_DIR` volume, optional `ADUS_CODEGRAPH_BIN`.
- Mark this spec `Status: implemented` and add it to SPEC §10 when done.

## 6. Left to the builder

- Exact codegraph CLI commands, flags and JSON shapes for indexing, symbol lookup and references, **verified against the pinned v1.6.7 release** (README details were partly from a summary). If a needed command or `--json` output does not exist, raise it before designing around it.
- Archive layout of the release assets (it bundles its own runtime) and which file is the entrypoint.
- Where codegraph writes its index and config (in-clone `.codegraph/`, `HOME`, etc.) and how to keep both inside the per-review scratch area; whether auto-sync/watch must be disabled by flag or env.
- Test strategy for the runner without a new `dyn` seam (closed enum / generic / `cfg(test)` fake); integration tests reuse existing fakes and `#[sqlx::test]`.
- New crate dependencies for download and extraction (prefer ones already in the workspace; `reqwest` is already used).
- Which crate owns the catalog enum and installer (likely `core` for the enum, `adus`/`server` for install, `review` for the runner and tools) within the existing acyclic dependency rules.
- Exact caps (entries per result, wait-for-index cap, download size cap) within the limits above.

## 7. Open for the product owner

- Final user-facing name of the section ("Plugins" vs "Add-ons" / "Integrations").

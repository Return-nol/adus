# Plugins: codegraph code search for review agents — Design

Status: implemented (2026-11-30)
Date: 2026-11-30

## Deviations from this design (as built)

The code follows this design except for the points below. Where a section of this spec differs, the code and [SPEC.md §8.7](../../SPEC.md) are right; §5.4, §5.5 and Appendix A.6 were corrected to match.

- `find_callers` lists the call-site lines taken from the `line` of each kept `calls` edge (A.4) instead of scanning each caller's line range, because codegraph gives no caller end line; it does not use the row's own `lines` field. It shows at most 20 callers (codegraph's default `--limit`, not 30) and says so when codegraph reports the list as cut (its `truncated` flag, top level or on any `definitions[]` group; the row count is not a signal because the 20-row limit also counts rows Adus drops).
- A caller is dropped only when every one of its `calls` edges is an `interface-impl` link (trait declaration to implementation, A.4); other synthesized edges (callbacks, events, function pointers) stay.
- Index success needs `init -y` followed by `status --json` reporting `index.state == "complete"`, because `init` exits 0 on an empty tree. The child environment carries every A.6 variable (never `CODEGRAPH_NO_WATCH`), and the scratch `HOME` sits outside the clone.
- The installer resolves `bin/codegraph` under the archive's single top-level directory (no per-architecture hard-coded directory name) and fails when there is not exactly one top-level directory or the launcher is missing. linux-arm64 is pinned but its layout is assumed, not inspected.
- Installs are routed by plugin id to a per-plugin function (`codegraph::provision`) instead of living in the registry, and the `ADUS_CODEGRAPH_BIN` version check is the pure helper `check_version`, tested without a fake process.
- The `adus doctor` CLI has no codegraph check (it has no live registry and never installs); only `/api/v1/admin/doctor` reports it, and only when the plugin is switched on.
- `GET /api/v1/plugins` returns `version` only when the plugin is `ready`.
- An index failure or timeout is logged at debug level only; there is no review-log line (§5.4 said "debug + review log").
- A Windows `.cmd` override that times out may leave a `node` grandchild running; Windows is dev-only through `ADUS_CODEGRAPH_BIN`.
- Not yet verified when this spec was marked implemented: the Linux/Docker gate (Linux test run, image build with `libstdc++6`, installing codegraph in the image, the non-dumpable check, linux-arm64).

## 1. Intent

Review agents explore code outside the diff with four text tools (`read_file`, `grep`, `list_dir`, `find_files`, SPEC §8.3). Traces show most `grep` calls are really symbol lookups done by regex (`func .*Exists\(`, `GetCache\(`, `AddTask|GetHash\(`, `RunMigrations`); one 8-file PR took 27 Finder steps with 30 greps and 59 reads. We want agents to ask structural questions directly — "where is X defined", "who calls X" — so they find relevant code outside the diff with fewer, more accurate steps.

[codegraph](https://github.com/colbymchenry/codegraph) (MIT) builds a tree-sitter symbol/call graph of a checkout (35+ languages, including Rust, TS, Go, Java, C#) and answers those questions from a CLI with JSON output. Adus integrates it as an **optional, admin-toggled plugin**: turning it on downloads a pinned codegraph build into persistent storage; reviews then index each clone and give agents two extra tools.

"Plugins" is the working name for a **fixed, built-in catalog** of optional add-ons that Adus knows how to install and use. Users cannot install their own. codegraph is the only entry today; a later "post-review" add-on (e.g. one that modifies review output) would be added as a new catalog entry with its own code once a real use case exists.

## 2. Goals, non-goals, anti-goals

**Goals**
- An admin can turn codegraph on or off from the web settings page and see its install status (not installed / installing / ready / failed with a reason).
- When on and ready, every review with a clone indexes it in the background and agents get `find_symbol` and `find_callers`.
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
- Index failure or timeout is logged at debug level only (no review-log line), never fails the review; the new tools then answer "index unavailable, use grep".

### 5.5 Agent tools

Two new read-only tools, added to the same `ToolCall` closed enum and `read_only_defs()` list, offered wherever the four existing read-only tools are offered (Finder, Verifier, rules evidence), **only when codegraph is enabled and ready** for that review:

- **`find_symbol`** — input: symbol name (optional kind / path filter). Output: matching definitions with path, line range, kind, signature, and a capped source excerpt. codegraph's `query` is fuzzy and may rank other symbols above an exact match (seen with v1.4.1: two `toolbox()` functions above the `Toolbox` struct), so Adus lists exact-name matches first, then other matches.
- **`find_callers`** (my call; renamed from `find_references`) — input: function/method name (optional path to disambiguate). codegraph's `callers` returns only the calling functions (name, kind, path, start line) and covers calls, not type uses or imports. Adus lists under each caller the call-site lines it takes from the `line` of each kept `calls` edge (A.4; at most 5 per caller), not from the row's `lines` field, and does no range scan because codegraph gives no caller end line. It shows at most 20 callers (codegraph's default limit) and says so when codegraph's `truncated` flag reports a cut list (the number of kept rows is not a signal: the limit also counts dropped `imports` and `interface-impl` rows). A caller whose only `calls` edges are `interface-impl` links (a trait declaration linked to its impl) is dropped (A.4). The tool description says plainly that it covers direct calls the index resolved, so dynamic dispatch may be missed and `grep` remains the fallback.

Rules for both:
- If indexing is still running, the call waits up to a short cap (proposed 30 s) for it, then returns "index not ready, use grep" (not an error that ends the loop).
- Every path in the output is re-validated through `RepoWorkspace::resolve`; results pointing at secret files, `.git`, or `.codegraph` are dropped.
- Output goes through `redact_secrets` before caching (`run_cached`), uses the shared `ToolCache`, and has size caps in line with existing tools (≤ 8,000 chars; entry caps documented in the tool description, with a `[... truncated: ...]` tail).
- A `CoverageLedger` credit is **not** given for `find_symbol` excerpts (only `read_file` credits coverage), unless the builder finds it trivially consistent with §8.4.
- Finder/Verifier prompts get one line of guidance: prefer `find_symbol` / `find_callers` for definitions and call sites; use `grep` for strings, config keys, SQL and text.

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

## Appendix A: codegraph v1.6.7 CLI contract

Recorded 2026-11-30 by the Task 1 spike. The win32-x64 build was run on Windows 11 against a copy of `crates/plugins/tests/fixtures/sample-repo/` (made a git repo with one commit, like a review clone). The linux-x64 archive was hash-checked and listed but never run. The JavaScript in `lib/dist/` is identical in both archives (same file list; `lib/dist/bin/codegraph.js` is byte-identical), so the CLI behaviour seen on Windows applies to Linux except where noted. Anything marked **(from source, not observed)** was read in the shipped `lib/dist/*.js` (compiled from `src/*.ts` at v1.6.7) and not seen at run time.

### A.1 Archives

| Asset | Bytes | SHA-256 (matches the pinned value) |
|---|---|---|
| `codegraph-linux-x64.tar.gz` | 65,245,706 | `55910bef8053997c5ffd0224e87d6543a498f0ad7ac320458fb33df662217a16` |
| `codegraph-win32-x64.zip` | 56,032,608 | `b2c7c9d71ecb7616103f50b9592e15cbc21877667d3c4f530a48ed354060ad2c` |

**linux-x64 tar.gz:** GNU-format tar (`ustar  ` magic), 1,736 entries: 60 directories, 1,676 regular files, **no symlinks and no hardlinks**. No absolute paths and no `..` components; the longest path is 95 characters, so no long-name extension headers. Owner `runner/runner` (ignore on extract). Every entry sits under one top-level directory `codegraph-linux-x64/`, which holds `bin/`, `lib/` and `node`. Unpacked size is about 296 MiB (310,255,301 bytes of file data); the plan's `DOWNLOAD_MAX_BYTES` caps the compressed download only, and the data volume needs about 300 MiB per installed version.

- **Entrypoint:** `codegraph-linux-x64/bin/codegraph`, a 1,103-byte POSIX `sh` script. It follows symlinks to itself, sets `DIR` to the bundle root (`$(cd "$(dirname "$SELF")/.." && pwd)`), exports `CODEGRAPH_HOST_PPID=${CODEGRAPH_HOST_PPID:-$PPID}`, and runs `exec "$DIR/node" --liftoff-only --disable-warning=ExperimentalWarning --max-semi-space-size=16 "$DIR/lib/dist/bin/codegraph.js" "$@"`. It needs `/bin/sh`, `dirname` and `pwd` (and `readlink` only when it is reached through a symlink).
- **Exec bits in the archive (mode 0755), 67 files:** `bin/codegraph`, `node` and `lib/dist/bin/codegraph.js` (3), 62 `*.wasm` grammar files, and `lib/node_modules/sisteransi/{package.json,readme.md}` (2). Only `bin/codegraph` and `node` need the exec bit to run; the others are read as data. All other files are 0644 and directories 0755. Applying the archive modes as-is is enough.
- **Runtime:** the bundled `node` is Node v24.22.1 (version string inside the binary; the Linux binary was not run). It is an x86-64 glibc ELF with interpreter `/lib64/ld-linux-x86-64.so.2` and these `NEEDED` libraries: `libdl.so.2`, `libstdc++.so.6`, `libm.so.6`, `libgcc_s.so.1`, `libpthread.so.0`, `libc.so.6`, `ld-linux-x86-64.so.2`. It needs at most `GLIBC_2.28` and `GLIBCXX_3.4.21`. The native addon `lib/kernel/codegraph-kernel.node` needs `libgcc_s.so.1` and `libc.so.6` with at most **`GLIBC_2.34`**. So it does not run on musl/Alpine. `debian:trixie-slim` (glibc 2.41) should be enough, but whether `libstdc++6` is present in the runtime image is **not verified** (Debian's `apt` depends on it, so it is normally there). Task 9's Linux gate should run `codegraph version` in the real image.
- **git at run time:** in a git work tree, codegraph lists files with `git ls-files` / `git rev-parse` / `git check-ignore` (`execFileSync('git', …)`, 5–30 s timeouts) **(from source, not observed)**. So the child's `PATH` must contain `git`, or `.gitignore` is not honoured.

**linux-arm64 tar.gz: not covered by this spike.** `codegraph-linux-arm64.tar.gz` (pinned sha256 `bc1628a1c1aed58db08976fcbf7f297c9a166b6a112c09ca08c588549c4e4dec`) was **not downloaded, hash-checked or listed**; only the win32-x64 and linux-x64 downloads were approved. Its layout is assumed to mirror linux-x64, with top-level directory `codegraph-linux-arm64/` holding `bin/codegraph`, `node` and `lib/`. The source read here only partly backs that name. codegraph's own Windows upgrader builds the asset name as `codegraph-${target}.zip` with `target = win32-${arch}`, and expects an inner directory `codegraph-${target}` (`lib/dist/upgrade/index.js`). That confirms the `codegraph-<platform>-<arch>/` pattern for Windows **(from source, not observed)**, but the Linux install path goes through `install.sh`, which is not in the archive, and the release workflow was not read. That upgrader also falls back to the staging root when the inner directory is missing. **The installer should not hard-code the top directory name.** It should find the archive's single top-level directory, fail if there is not exactly one, and resolve `bin/codegraph` under it. The arm64 `node` and `codegraph-kernel.node` glibc requirements are likewise unverified. Task 9 (or an approved download) should check the arm64 listing and hash before arm64 is advertised as tested.

**win32-x64 zip:** 1,737 entries under `codegraph-win32-x64/`: `bin/codegraph` (sh, for Git Bash), `bin/codegraph.cmd` (`@"%~dp0..\node.exe" --liftoff-only --disable-warning=ExperimentalWarning --max-semi-space-size=16 "%~dp0..\lib\dist\bin\codegraph.js" %*`), `node.exe` (Node v24.22.1, observed), `lib/`. Windows has no download path in Adus (`ADUS_CODEGRAPH_BIN` only). An operator pointing `ADUS_CODEGRAPH_BIN` at `codegraph.cmd` makes Rust spawn a batch file through `cmd.exe`. A runner that wants to avoid batch-argument quoting can instead run `node.exe` with the three flags and `lib\dist\bin\codegraph.js` (this is exactly what `codegraph.cmd` does; the spike ran it both ways).

Launching `codegraph.js` **without** `--liftoff-only` makes it re-launch itself once through `spawnSync(process.execPath, …)`. This can be turned off with `CODEGRAPH_NO_RELAUNCH=1` **(from source, not observed)**. The launchers always pass the flag, so no second process was seen.

### A.2 Commands (exact)

`<root>` below is the absolute clone root. The spike passed it as a Windows path (`C:\…`). The child ran with `stdin` = `/dev/null` and its cwd = `<root>`.

| Purpose | Command | Exit / output |
|---|---|---|
| Version / smoke test | `codegraph version` (also `--version`, `-v`) | exit 0; stdout is exactly `1.6.7\n` (LF, no prefix, no colour, nothing on stderr). Fixture: `version.txt`. |
| Headless full index of a fresh clone | `codegraph init -y <root>` | exit 0 after about 1.7 s for the 4-file sample (about 3.3 s for the 124-file `crates/` tree). It writes `<root>/.codegraph/` and builds the full index in the same run; nothing is prompted (`-y` takes every default). stdout is human progress text (`@clack/prompts` box glyphs, includes the absolute root path); stderr is empty. **Never surface this text to the model.** |
| Quiet full rebuild of an initialised root | `codegraph index -q <root>` | exit 0 with **no output at all**; exit 1 if `!result.success` or on error; exit 1 with `[ERR] CodeGraph not initialized in <root>` (stderr) when `init` has not run. `index` requires a prior `init`. |
| Post-index health check | `codegraph status --json <root>` | exit 0; one JSON line. Use `initialized == true` and `index.state == "complete"` (values: `"indexing"`, `"complete"`, `"partial"`, `"failed"`, `null` (from source)). `--strict` also exits 1 when any language is "unparsed", which is too strict for real repositories. Fixture: `status_complete.json` (verbatim, except that `projectPath`/`indexPath` were replaced by the placeholders `C:\ROOT\sample-repo` and `C:\ROOT\sample-repo\.codegraph`; real output has absolute native paths). |
| Symbol query | `codegraph query <name> --kind <kind> --limit <n> --json -p <root>` | exit 0; stdout is a JSON array (A.3). Fixtures: `query_exact.json` = `query Cache --kind struct --limit 5 --json -p <root>`, `query_fuzzy.json` = `query cache --limit 10 --json -p <root>`. |
| Callers | `codegraph callers <name> --json -p <root>` (optional `--file <path-or-suffix>`, `--limit <n>`, default 20) | exit 0; stdout is a JSON object (A.4), **except when the symbol is unknown** (see below). Fixtures: `callers.json` = `callers normalize_key --json -p <root>`, `callers_none.json` = `callers render_report --json -p <root>`, `callers_not_found.txt` = `callers nosuchsymbol --json -p <root>`. |

Notes that later tasks rely on:

- **`init` exit status is weak.** `init -y` exits 0 even when it found no files (`! No files found to index`, observed in an empty directory). It also never checks `result.success` (from source, not observed): only a thrown error exits 1. Run `status --json` after `init` and require `index.state == "complete"`. Running `init` again on an initialised root does not re-index; it exits 0 with `Already initialized` (from source).
- `init`/`index` refuse a root that is the filesystem root, equal to `HOME`, or a **parent of `HOME`** (exit 1 unless `--force`; `os.homedir()` is `USERPROFILE` on Windows and `HOME` on Unix) (from source, not observed). The per-review scratch `HOME` must therefore sit **outside** the clone (a sibling dir), never inside it.
- **Options end with `--`.** `codegraph query --json --limit 3 -p <root> -- normalize_key` works (observed). Put every option before `--` and the name after it, so a name starting with `-` cannot be read as an option.
- `query`: `--limit` defaults to 10. When more than `limit` results exist, the JSON holds exactly `limit` items and `Results truncated at <n>; pass --limit to widen.` goes to **stderr** (observed with `--limit 2`). No match gives `[]\n`, exit 0. An unknown `--kind` (e.g. `bogus`) also gives `[]`, exit 0. Valid kinds: `file, module, class, struct, interface, trait, protocol, function, method, property, field, variable, constant, enum, enum_member, type_alias, namespace, parameter, import, export, route, component, union` (from source).
- `query` is a ranked fuzzy/full-text search: it is case-insensitive (`cache` and `Cache` gave the same list) and it matches by prefix (`norm` → `normalize_key`). It also returns `file` and `import` nodes (e.g. `cache.rs`, and `use crate::cache::{…}` as kind `import`, name `crate`). Results are ordered by `score` (unbounded, relative only), with generated files last. Adus still has to put exact-name matches first and should drop `file`/`import` kinds unless asked for them. **`--limit` is applied by codegraph before Adus reorders.** An exact match ranked below the limit is never returned, so Adus should over-fetch (ask for more than it shows, e.g. `--limit 30` to show 10), then reorder and cap.
- `query` accepts qualified names (observed, `--limit 5`). `Cache::fetch` ranked `Cache::fetch` first, then `Cache::new`, `Cache::insert`, struct `Cache` and `Store::fetch`. `Store::fetch` ranked `Store::fetch` first, then trait `Store`, file `store.rs`, `Cache::fetch` and `lookup`. `Cache::new` ranked `Cache::new` first. Each of these runs printed the truncation notice on stderr, so other matches existed. The exact-first rule should therefore compare the query against `qualifiedName` as well as `name`.
- `callers` resolves the name **exactly and case-sensitively**. It also accepts qualified names (`Cache::fetch`) and narrows with `--file src/cache.rs` (path or suffix). `normalize`, `NORMALIZE_KEY` and `src/report.rs` were all "not found".
- **Unknown symbol for `callers` is not JSON.** stdout is one plain-text line and the exit code is still 0. Examples: `[i] Symbol "nosuchsymbol" not found\n`, or with suggestions `[i] Symbol "normalize" not found — did you mean: normalize_key, crate?` The `—` is U+2014, even in ASCII mode. The `[i]` prefix is the ASCII glyph. On Linux with `TERM` unset it would be `ℹ` unless `CODEGRAPH_ASCII=1` (from source). A parser should treat "stdout does not start with `{`" as "no such symbol", not as a parse error. An empty name also goes down this path and prints suggestions.
- `query`/`callers` on an uninitialised root exit 1 with `[ERR] CodeGraph not initialized in <root>` on stderr. With `-p`, codegraph first **walks up the parents** of `<root>` looking for an initialised `.codegraph/` and uses the nearest one it finds. Adus should only query after its own index step succeeded.
- When an indexed file changed on disk after indexing, a warning goes to stderr in `--json` mode and the JSON gains `changedOnDisk: [paths]` (from source). This cannot happen in a review clone that nobody edits.
- Timing on Windows: `query`/`callers` take about 0.3 s each against the 124-file index (node start-up dominates).

### A.3 `query --json` shape

A JSON array (pretty-printed, 2-space indent), one element per hit: `{ "node": Node, "score": number }`. The type also allows an optional `highlights: string[]`, which was not seen. `Node` fields seen:

| Field | Type | Notes |
|---|---|---|
| `id` | string | `"<kind>:<32 hex>"` (stable across runs for the same content), or `"file:<relative path>"` for files |
| `kind` | string | one of the kinds in A.2 |
| `name` | string | simple name (`new`, `fetch`; `crate` for a Rust `use` import; `cache.rs` for a file) |
| `qualifiedName` | string | `Cache::new`, `Store::fetch`; plain name for free functions; relative path for files |
| `filePath` | string | **relative to the root, `/`-separated** on Windows too (e.g. `src/cache.rs`) |
| `language` | string | e.g. `rust` |
| `startLine`, `endLine` | number | **1-based, inclusive**; the range is the item itself, without its doc comment (`struct Cache` = 4–6; doc comment on line 3). A trait method declaration is a single line (`Store::fetch` 4–4). A file node runs from 1 to **one past the last line**: `src/cache.rs` has 32 lines ending in `\n`, and its `endLine` is 33. Excerpt readers must clamp `endLine` to the real line count. |
| `startColumn`, `endColumn` | number | 0-based |
| `docstring` | string, optional | doc-comment text without the `///` |
| `signature` | string, optional | absent for structs/files; for functions/methods it is the parameter list and return type, e.g. `(key: &str) -> String`; for imports it is the whole `use …;` line |
| `visibility` | string or `null` | `public`/`private`/…; `null` for files and imports |
| `isExported`, `isAsync`, `isStatic`, `isAbstract` | bool | |
| `returnType` | string, optional | normalised (`String`, `Option`, `self`) |
| `updatedAt` | number | ms since the epoch. **Varies per run**, so tests must not compare it |

The type also allows `decorators?: string[]` and `typeParameters?: string[]` (from source). Unknown fields should be ignored when parsing. **`query` returns no source text** (only `signature` and `docstring`). Adus reads excerpts from the clone itself, by `filePath` and `startLine`..`endLine` (clamped), through `RepoWorkspace::resolve`.

### A.4 `callers --json` shape

One JSON object (pretty-printed):

| Field | Type | Notes |
|---|---|---|
| `symbol` | string | the name as given |
| `targets` | array of Definition | every definition the name resolved to |
| `ambiguous` | bool | `true` when there is more than one distinct definition (e.g. `fetch` → `Cache::fetch` and `Store::fetch`) |
| `aggregation` | `"definition"` or `"union"` | `"union"` when ambiguous |
| `file` | string, optional | present only when `--file` was given |
| `filteredOut` | bool | `true` when `--file` matched no definition, so all are shown |
| `note` | string, optional | explains `filteredOut` |
| `changedOnDisk` | string[], optional | see A.2 |
| `definitions` | array | one per definition group: `{ definition: Definition, roots: [id], callers: [CallerRow with id], edges: [Edge], total, limit, truncated }` |
| `callers` | array of CallerRow | **the union across definitions, capped at `limit`**; this is the list to use |
| `total` | number | callers before the cap |
| `limit` | number | default 20 |
| `truncated` | bool | `total > limit` (observed with `--limit 1`: 1 row, `total` 3, `truncated: true`) |

`Definition` = `{ name, kind, filePath, startLine, id, qualifiedName, language }`.

`CallerRow` = `{ name, kind, filePath, startLine, relationships: string[], lines: number[], recursive: bool }`, plus `id` inside `definitions[].callers`.

- **There is no end line for a caller.** Only `startLine` (1-based) of the calling item is given. In return, `lines` holds the **1-based call-site lines** inside that caller: `lookup` → `[6]`, `Cache::insert` → `[16]`. It comes from the edges' `line` (at most one entry per distinct line; the human output shows the first 10). If Adus needs the caller's full range (e.g. to scan it as §5.5 describes), it must get `endLine` from `query`. With `lines` present, that scan is likely unnecessary. This is for the product owner or plan to decide.
- `relationships` holds edge kinds such as `"calls"` and **`"imports"`**. A file that imports the symbol appears as a caller with `kind: "file"`, `name: "report.rs"`, `startLine: 1`, `relationships: ["imports"]`, `lines: [1]`. Adus should drop rows without `"calls"` in `relationships` (or list imports separately). **That filter alone does not remove the trait-declaration row below.**
- **Trait dispatch: false caller.** Calling `cache.fetch(&key)` on a `&Cache` resolved to `Cache::fetch` (caller `lookup`, line 7). codegraph also links the trait declaration to the impl, so `Store::fetch` shows up as a caller of `Cache::fetch` with `relationships: ["calls"]`, `kind: "method"`, `filePath: "src/store.rs"`, `startLine: 4`, `lines: [4]` and `recursive: false`. It is not a call site. `Store::fetch` itself has 0 callers. Fixture: `callers_trait.json` = `callers Cache::fetch --json -p <root>`; the bare `fetch` (ambiguous, `union`) and `fetch --file src/cache.rs` gave the same row.
  - **Rule to drop it (holds on the evidence):** the edge behind that row, in `definitions[].edges`, is `{ "source": "<Store::fetch id>", "kind": "calls", "metadata": { "synthesizedBy": "interface-impl", "via": "fetch", "registeredAt": "src/cache.rs:21" }, "line": 4, "provenance": "heuristic" }`. It has no `column`, no `resolvedBy` and no `confidence`. The real call edge from `lookup` has `metadata.resolvedBy: "instance-method"`, `confidence: 0.9`, `column: 4` and `provenance: null`. So Adus should work from `definitions[]` (whose `callers` carry `id`), not the top-level `callers` union (which has no `id`). It keeps a caller row only if at least one edge with `source == row.id` and `kind == "calls"` has no `metadata.synthesizedBy`, and puts in its call-site lines only from such edges.
  - Fallback if the edges cannot be used: drop a `method` row whose `lines` is exactly `[startLine]` and whose `name` equals the target's `name`. This also matches the declaration-line shape, but it is weaker, because a one-line method that really calls a same-named method would be dropped too.
  - Only `synthesizedBy: "interface-impl"` was seen. The source writes about 60 other values (from source, not observed). Some link a declaration to its implementation, such as `go-implements`, `cpp-override` and `kotlin-expect-actual`. Others are real indirect calls, such as `callback`, `fn-pointer-dispatch`, `event-emitter` and `jsx-render`. Dropping every edge that has `synthesizedBy` matches the tool's promise of "direct calls the index resolved", but it loses those dispatch links. Dropping only `interface-impl` (plus the other declaration-link kinds) keeps them. That choice is left to the plan (Task 4/6). Either way, the Rust `interface-impl` row in `callers_trait.json` is dropped. Dynamic dispatch through `dyn Store` was not tested.
- Order: non-test callers first, then test callers (from source); within each, index order.
- `Edge` (inside `definitions[].edges`) = `{ source, target, kind, metadata: { confidence, resolvedBy, refName }, line (1-based), column (0-based), provenance (null or "tree-sitter" | "scip" | "heuristic") }`.
- A symbol that exists but has no callers gives the full object with `callers: []`, `total: 0` (`callers_none.json`; `Cache::new` behaves the same).

### A.5 Files written, daemon, watcher, telemetry

- **Index location:** always `<root>/.codegraph/`, holding `.gitignore` (229 bytes: `*` and `!.gitignore`, so git ignores the folder's contents but the `.codegraph/` folder itself still shows as untracked in `git status`), `codegraph.db`, `codegraph.db-wal` and `codegraph.db-shm` (WAL mode; `-wal`/`-shm` were left behind after a read-only query). During a rebuild it also holds `writer.pid` / `rebuild.pid`, and on errors `errors.log` (from source). With MCP/daemon use it would also hold `daemon.pid`, `daemon.log` and `daemon.sock` (from source); none appeared in any spike run. `CODEGRAPH_DIR` only renames the folder: it must be a plain name, with no separators or `..` (from source). On a WSL `/mnt/<drive>` path the default name becomes `.codegraph-wsl`. **Set `CODEGRAPH_DIR=.codegraph` so the name is always the same**, and hide `.codegraph` like `.git`. The index cannot be placed outside the root.
- **Outside the root:** with `HOME`, `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `XDG_{CONFIG,CACHE,DATA,STATE}_HOME`, `TEMP` and `TMP` all pointed at a scratch dir, the only thing written outside the root was `TEMP/node-compile-cache/v24.22.1-x64-…/` (Node's compile cache, about 43 small files). Nothing was written to `~/.codegraph` (scratch or real), and the real `~/.codegraph`, `%LOCALAPPDATA%\codegraph`, `%APPDATA%\codegraph` and `%TEMP%` were unchanged (before/after snapshot). Without the telemetry env, codegraph would write `~/.codegraph/telemetry.json` and `telemetry-queue.jsonl` (from source, not observed). The MCP daemon registry lives in `~/.codegraph/daemons/` (from source).
- **No daemon from `version`, `init`, `index`, `status`, `query`, `callers`.** After every command no process from the spike bundle was left running (checked with `Win32_Process` filtered on the bundle path), no `daemon.pid` existed, and no named pipe `\\.\pipe\codegraph-<hash of root>` existed. The only codegraph pipe on the host belonged to the user's own v1.4.1 daemon. A detached daemon is spawned only by the MCP server (`serve --mcp`) (from source). **`CODEGRAPH_NO_DAEMON=1`** opts out of that (from source; it does not change any CLI command used here). Set it anyway.
- **No file watcher from these commands.** `FileWatcher` is created only by the MCP server and by `codegraph ui` (from source).
- **Do NOT set `CODEGRAPH_NO_WATCH=1` for `init`.** With it set, `init -y` in a git repository **installs git hooks** `post-commit`, `post-merge` and `post-checkout` into `<root>/.git/hooks/` to keep the index in sync (observed). The same happens on a WSL `/mnt/<drive>` path. **Set `CODEGRAPH_FORCE_WATCH=1` instead**: that makes the "watching disabled" check return nothing, so `init` never offers or installs hooks (observed: no hooks with it set). This only affects that decision, because the CLI starts no watcher.
- **Watchdog child:** `init` and `index` start one **non-detached** helper, `node -e <watchdog source> <parent pid> …` (stdin pipe, parent is the main process). It exits with the command (observed: present during `init`/`index`, gone afterwards). **`CODEGRAPH_NO_WATCHDOG=1`** prevents it (observed: only the main process during `index`). On Unix, killing the process group also covers it.
- **Telemetry:** `DO_NOT_TRACK=1` (any value except empty, `0` or `false`) or `CODEGRAPH_TELEMETRY=0` turns telemetry off and nothing is recorded or written (from source). The observed result matches: with both set, no `telemetry*.json*` files appeared anywhere. A contrast run without them was not done, because it would have sent data. Update checks run only in MCP paths and are off with `DO_NOT_TRACK` or `CODEGRAPH_NO_UPDATE_CHECK=1` (from source).
- **Never run `codegraph` with no arguments.** With no subcommand it starts the interactive agent installer (from source).

### A.6 Recommended child environment

On top of the plan's cleared environment (`PATH` with `git`, plus `SYSTEMROOT`/`WINDIR` on Windows; `HOME`, `USERPROFILE`, `XDG_*`, `TEMP` and `TMP` set to a per-review scratch dir **outside** the clone; `APPDATA`/`LOCALAPPDATA` under it on Windows):

```
CODEGRAPH_TELEMETRY=0
DO_NOT_TRACK=1
CODEGRAPH_NO_DAEMON=1
CODEGRAPH_NO_UPDATE_CHECK=1
CODEGRAPH_FORCE_WATCH=1      # never install git hooks (do NOT set CODEGRAPH_NO_WATCH)
CODEGRAPH_NO_WATCHDOG=1      # no helper child process
CODEGRAPH_DIR=.codegraph     # fixed index folder name
CODEGRAPH_ASCII=1            # deterministic "[i]"/"[ERR]" prefixes on every OS
NO_COLOR=1
```

The fixtures were produced with this set, except `CODEGRAPH_DIR` (the default `.codegraph` applied), on a cleared environment. A second run with the full set, `CODEGRAPH_DIR` included, wrote the index to `<root>/.codegraph`, reported `index.state: "complete"`, installed no hooks, and returned `callers` output byte-identical to `callers.json` (observed; callers rows carry no timestamps). The JSON fixtures contain root-relative `/` paths, except `status_complete.json`, whose `projectPath`/`indexPath` hold the placeholder absolute paths `C:\ROOT\sample-repo` and `C:\ROOT\sample-repo\.codegraph` (real `status --json` output has absolute native paths). The `init` progress text, which is not a fixture, also names the absolute root. Fields that change between runs: `updatedAt` in `query` output (and `lastIndexed` in `status`). Node `id`s were the same across runs. Three fixtures go beyond the brief's list: `callers_not_found.txt` (the non-JSON stdout of an unknown `callers` symbol, which the parser must handle), `callers_trait.json` (the trait-declaration false caller, A.4) and `status_complete.json` (`status --json` for the index-health check, with placeholder paths).

### A.7 Gate (plan Task 1 Step 4)

Passed. `query` and `callers` both have `--json` output, and no daemon or watcher is started by the commands Adus uses. The only child process (the watchdog) is not detached and can be turned off with `CODEGRAPH_NO_WATCHDOG=1`.

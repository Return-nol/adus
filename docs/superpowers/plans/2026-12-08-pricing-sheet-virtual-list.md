# Model Pricing Sheet Virtual List Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Keep the Model pricing sheet responsive with thousands of models by virtualizing its list.

**Architecture:** One component (`pricing-sheet.svelte`): the list gets its own scroll area and renders only visible rows through `@tanstack/svelte-virtual`, with measured row heights.

**Tech Stack:** SvelteKit / Svelte 5 runes, shadcn-svelte, `@tanstack/svelte-virtual`.

**Spec:** `docs/superpowers/specs/2026-12-08-pricing-sheet-virtual-list-design.md`

## Global Constraints

- Follow `web/AGENTS.md` and `docs/DESIGN.md`: `#lib/...` imports, compute with `$derived` (not `$effect`) where possible, observe the DOM with `{@attach}` or handlers, key rows by `model_id`.
- Dependency: `@tanstack/svelte-virtual` `^3.13.58`, added with `pnpm -C web add`.
- Virtualizer values: `estimateSize` 76, `overscan` 10, item key `model_id`, rows measured with `measureElement` (`data-index`).
- Row markup, copy and classes unchanged; only the list container and positioning change.
- No browser automation. Verify with `pnpm -C web check` (0 errors), `pnpm -C web build`, `npx @sveltejs/mcp svelte-autofixer`.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Never push.
- **Clean-room and no-assumption rule (verbatim from AGENTS.md):**
  1. **Kodus community code** (https://github.com/kodustech/kodus-ai, anything outside `libs/ee/**` and not named `*.ee.*`) may be read as a behaviour reference and inspiration. Never port or translate it line by line: Adus code, prompts, and schemas are written fresh. **Kodus enterprise code** (`libs/ee/**`, `*.ee.*`) is never opened, fetched, or searched, not even to look.
  2. **Order of authority:** the task brief (or active unmerged change spec), then [docs/SPEC.md](docs/SPEC.md) (and [DESIGN.md](docs/DESIGN.md) for `web/`), then this file and the existing Adus code. Kodus community behaviour (or public provider/git docs for wire formats) only fills a gap none of those settles. Never guess from memory of how Kodus or another tool works; if a gap remains, raise it instead of assuming.
  3. **Openness:** every implementer report lists its assumptions under an `"Assumptions"` heading and cites each Kodus community file consulted (path) and the behaviour taken from it.
  4. **Reviewers** flag as **Important** any line-by-line port or translation, anything that looks derived from Kodus enterprise code, uncited Kodus use, unstated assumptions beyond the brief/spec, redundant unit tests, and missing [docs/SPEC.md](docs/SPEC.md) updates when SDD completes.
  5. **Plans and prompts:** every new plan repeats this rule in its Global Constraints, and every implementer and reviewer subagent prompt carries it verbatim.

## Review Focus

- Switching segment or typing a query while scrolled deep: the list must scroll back to the top and show rows (no blank area from a stale offset).
- A catalog reload after Sync/Save/Reset changes `filtered`: count and keys update, no stale or duplicated rows.
- The add/edit form opening above the list shrinks the list area: rows still render and stay measured.
- Narrow sheet (mobile): rows wrap taller than 76 px; measured heights must prevent overlap.
- Empty / loading / error states still show instead of an empty scroll area.

---

### Task 1: Virtualize the pricing list

**Files:**
- Modify: `web/package.json`, `web/pnpm-lock.yaml`
- Modify: `web/src/lib/components/usage/pricing-sheet.svelte`

- [ ] **Step 1:** `pnpm -C web add @tanstack/svelte-virtual@^3.13.58`.
- [ ] **Step 2:** Restructure the sheet body: the body is `flex min-h-0 flex-1 flex-col gap-4 p-5` (no longer the scroller); status bar, form and toolbar are `shrink-0`; the list wrapper is `min-h-0 flex-1 overflow-y-auto rounded-lg border border-border bg-card` bound as the scroll element. Error and empty/loading states keep their current markup.
- [ ] **Step 3:** Create the virtualizer (store from `createVirtualizer`), update `count` / `getItemKey` when `filtered` changes (`$virtualizer.setOptions` or equivalent), scroll to index 0 when `segment` or `query` changes. Render `$virtualizer.getVirtualItems()` inside a `relative` spacer of `getTotalSize()` px, each row `absolute top-0 left-0 w-full` with `transform: translateY(start px)`, `data-index`, and measured with `measureElement` via `{@attach}`. Rows keep their divider (`border-b border-border` except the last).
- [ ] **Step 4:** `npx @sveltejs/mcp svelte-autofixer web/src/lib/components/usage/pricing-sheet.svelte` — fix every issue it reports.
- [ ] **Step 5:** `pnpm -C web check` → 0 errors, 0 warnings in this file; `pnpm -C web fmt:check` (or `prettier --check`) clean; `pnpm -C web build` succeeds.
- [ ] **Step 6:** Commit — `fix(web): virtualize the model pricing list`.

### Task 2: Docs

- [ ] **Step 1:** `docs/SPEC.md` §9 Token usage page: add that the `Model pricing` sheet list is virtualized (`@tanstack/svelte-virtual`) in its own scroll area under a fixed filter toolbar; §10 row for this spec. Mark the spec `Status: implemented`.
- [ ] **Step 2:** Commit — `docs: sync SPEC.md for the virtualized pricing list`.

# Model pricing sheet: virtual list

Date: 2026-12-08 · Status: implemented

## Why

Clicking **All** in the Model pricing sheet (`web/src/lib/components/usage/pricing-sheet.svelte`) freezes the page. After a catalog Sync the list holds thousands of models, and `{#each filtered}` renders every row (badges, Edit/Reset buttons, a 4-rate grid) at once. Each keystroke in the filter re-renders them all.

## Goals

- Switching to All, and typing in the filter, stay responsive with thousands of models.
- Row content and look are unchanged.

## Non-goals

- No API change, no server paging.

## Approaches

- **Virtual list with `@tanstack/svelte-virtual` (chosen by the user).** Only the rows in view (plus overscan) are in the DOM. Adds one dependency (`@tanstack/svelte-virtual` ^3.13.58, peer `svelte ^5` supported).
- Render cap with "Show more" (100 rows at a time). Smallest change, no dependency; not chosen.
- Server paging. Needs API work for a rendering problem; rejected.

## Design

- The sheet body becomes a column: error/empty state, status bar, add/edit form and filter toolbar are `shrink-0`; the model list is its own scroll area (`min-h-64 flex-1 overflow-y-auto`; the body still scrolls on short screens so the list never collapses when the form is open) and is the virtualizer's scroll element. The filter stays visible while scrolling.
- `createVirtualizer({ count: filtered.length, getScrollElement, estimateSize: () => 76, overscan: 10, getItemKey: (i) => filtered[i].model_id })`. Rows have variable height (rate grid is 2 columns below `sm`, names wrap, admin-only actions), so each rendered row is measured with `measureElement` (`data-index` on the row).
- The virtualizer options follow `filtered` (count and key) and the list scrolls back to the top when the segment or the search query changes.
- Applies to every segment (In use, Custom, All).

## Accepted trade-offs

- Rows out of view are not in the DOM: browser find (Ctrl+F) does not see them, and Tab only moves through rendered rows. The filter box is the way to find a model.

## Verification

`pnpm -C web check` (0 errors), `pnpm -C web build`, `svelte-autofixer` on the component, code inspection. No browser automation (AGENTS.md); the user checks the click-through.

## Docs

`docs/SPEC.md` §9 Token usage page: the Model pricing sheet list is virtualized (`@tanstack/svelte-virtual`) in its own scroll area; §10 entry. Mark this spec implemented.

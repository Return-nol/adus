# AGENTS.md — Web Dashboard (`web/`)

Binding visual spec: [DESIGN.md](../docs/DESIGN.md) · Functional spec: [docs/SPEC.md](../docs/SPEC.md)

## SvelteKit & API Conventions

- **Stack:** Svelte 5 runes and TypeScript with no state library. UI copy is in English.
- **Imports (`#lib`, never `$lib`):** SvelteKit 3 replaced `$lib` with `package.json` subpath imports (`#lib` / `#lib/*`). Always import from `#lib/...` and include extensions: `.js` for `.ts` modules (e.g. `#lib/api.js`, `#lib/session.svelte.js`, `#lib/utils.js`) and `.svelte` for components. Never re-add `alias` to `vite.config.ts` (triggers `config_option_deprecated_alias` and `tsconfig_invalid` warnings). `web/components.json` configures `shadcn-svelte` under `#lib`.
- **Auth & API calls:**
  - Signed-in pages live under `routes/(app)/`, whose `+layout.ts` checks `/auth/status` and `/auth/me` (redirects to `/setup` or `/login`) and sets `session.user` (`web/src/lib/session.svelte.ts`). `/login` and `/setup` redirect away in their own `+page.ts`.
  - All HTTP calls go through `web/src/lib/api.ts` (prefix `/api/v1`, `credentials: 'include'`, throws `ApiError`, redirects to `/login` on 401 unless `{ redirectOn401: false }`). Show a mutation failure with `toastError(e)` or `errorMessage(e)`; never write the fallback text yourself.
- **UI patterns & RBAC:**
  - Dialogs follow `web/src/lib/components/*-dialog.svelte`. Long edit forms use a right slide-over sheet like `rules/rule-sheet.svelte` (form fills the sheet, scrolling body, `Sheet.Footer` with Delete left, Cancel/Save right). Size a sheet with `data-[side=right]:` variants (e.g. `data-[side=right]:w-full data-[side=right]:sm:max-w-[560px]`); plain `w-*`/`max-w-*` lose to the base `w-3/4 sm:max-w-sm`.
  - Destructive actions confirm through `confirm({ title, text, run })` from `#lib/confirm.svelte.js` (one `ConfirmDialog` lives in the `(app)` layout; `action` defaults to Delete, `destructive: false` for neutral actions); notices use Sonner toasts (do not re-enable `richColors`).
  - Role `user` sees pages read-only with admin controls hidden or disabled via `session.user.role` (except Rules/Memory management and Profile).
  - Never reconstruct repository `display_name` in the frontend; always display the server-provided `display_name`.
- **Runes:** Keep API responses that are only reassigned in `$state.raw`; compute with `$derived`, not `$effect`; observe the DOM (IntersectionObserver, scroll sync) with `{@attach}` or event handlers, not effects; key `{#each}` by a unique value, never the index. Validate touched components with `npx @sveltejs/mcp svelte-autofixer <file>`.

## Building a Dashboard Page

Every page uses the same parts so headers, cards and widths line up. Workflow for a new or reworked page:

1. **Pick the shape** below that matches the data and copy its reference page.
2. **Compose it from the parts** (next subsection); add a shared part only when a second page needs it, following the shadcn-svelte part conventions (`WithElementRef`, bindable `ref`, `data-slot`, `cn`, rest props).
3. **Load the data in `+page.ts`** (see Data Loading); pages never fetch in `onMount`.
4. **Use the status hues only for status** (DESIGN.md › Semantic); everything else stays orange / neutral.
5. **Sync** `docs/SPEC.md` (behaviour) and this section (new parts or shapes).

### Page shapes

| Shape          | Use for                                       | Reference                                                |
| -------------- | --------------------------------------------- | -------------------------------------------------------- |
| Long form      | Settings edited and saved together            | `routes/(app)/settings`                                  |
| Resource cards | One card per resource, each with its own rows | `routes/(app)/repositories`, `routes/(app)/ai-providers` |
| Single list    | One filterable (optionally paged) list        | `routes/(app)/reviews`, `routes/(app)/users`             |
| Status report  | A summary plus grouped checks                 | `routes/(app)/system`                                    |
| Tabbed lists   | Several related lists under one scope         | `routes/(app)/rules`                                     |
| Usage report   | Totals, a chart and a breakdown over a range  | `routes/(app)/usage`                                     |
| Personal forms | A few small forms saved one at a time         | `routes/(app)/profile`                                   |

- **Long form:** `Page.SectionNav` (sticky, horizontally scrollable pill bar; active pill `bg-muted`) above one `Section` per group with an `id`. Field grids are one column below `lg` and two at `lg+`; label rows show the allowed range in muted mono on the right; number inputs use `NumberField` (unit suffix inside). The form ends with `Page.ActionBar`, its only Save: sticky bottom, card chrome and shadow, ghost Discard and primary Save disabled with "All changes saved" while clean, a pulsing orange dot and orange-tinted border while dirty. No form library: one typed form object in `$state` plus the last saved server value, `dirty` derived from both, a plain `validate(form)` returning per-field errors (shown after the first submit, `novalidate` on the `<form>`), server error codes mapped onto the same object, and section components taking `bind:form` (model: `#lib/components/settings/form.ts`).
- **Resource cards:** one `Section` per resource, as its own component when it keeps filter state (`repositories/connection-card.svelte`, `ai-providers/provider-card.svelte`). The header has the title (`text-lg`) with badges inline, a meta line or `MetaChip`s, and on the right one outline action plus a ⋯ `DropdownMenu` for the rest (destructive item last, after a separator). Then a `Section.Toolbar` (`SearchInput` + `SegmentedControl` with counts + "Showing X of Y", or an uppercase eyebrow + small "Add …" button) and `Section.Content flush` with `Rows.*`. Row destructive actions are ghost icon buttons that tint destructive on hover; a blocking problem in a card uses the destructive `Alert`.
- **Single list:** one `Section` with an `sr-only` `Section.Title`; the toolbar holds the filters and the summary; `Rows.*` inside; a `Section.Footer` pager (range + Page X of Y + Prev / Next) when the API pages. Filters that must cross pages belong on the server (Reviews' `hide_skipped`). A row that opens details gets `cursor-pointer`, a real button on its name for keyboard users, and opens a right-hand `Sheet` (`sm:max-w-md`) with an outcome banner, a bordered definition list and stat tiles; links and buttons inside the row keep their own action.
- **Status report:** a summary card tinted by the worst state (status icon tile, title, hint, passed / warning / failed `StatusPill`s) above one `Section` per group. Healthy rows are label-left, detail plus status icon right; repeated healthy items collapse into one "N / M" row with a Show all list. Problems are tinted blocks with an "Action needed" / "Failed" pill, Impact and Fix lines, commands as `CopyCode` chips, and a "Go to …" link to the page that fixes them.
- **Tabbed lists:** `Page.Header` without `divider` (the tab band draws the rule), then `Tabs.Root` (`ui/tabs`) holding `Page.TabList` with one `Page.Tab` per list (`count`, `tone="warning"` for a queue that needs attention) and one `Tabs.Content` per tab. A header-level filter that scopes every tab (Review Rules' Scope picker) sits in `Page.Actions`. Each tab is a Single list `Section`; prose items that don't fit columns (memories) are divided rows with their actions on the right (`rules/memory-item.svelte`). Load data once per scope and filter client-side so the tab and filter counts stay right.
- **Usage report:** the range picker (outline button + `Popover` with quick presets beside the `RangeCalendar`) and an icon Refresh in `Page.Actions`; a row of `StatTile size="lg"` totals (compact value, exact figure in `title`, a hint line); a `Section` with the chart (legend in `Section.Actions`, dashed placeholder when the range is empty); then a Single list `Section` whose toolbar switches the dimension with `SegmentedControl`, rows with a `bg-primary` share meter and right-aligned mono figures, and a `Section.Footer` total. Range and dimension live in the URL.
- **Personal forms:** `Page.Header divider` carrying the identity (avatar, title with role badge, email; a status pill in `Page.Actions`), then one `profile/split-row.svelte` per form: title and explanation in the left third, a `profile/form-card.svelte` on the right with a muted footer holding the state hint and the form's own submit. Submit stays disabled until the form changed and passes its live checks; server error codes land on the matching field. Use this instead of Long form when each form saves on its own.
- **Signed-out pages** (`routes/login`, `routes/setup`): wrap the form in `auth-shell.svelte` (title, description, optional `note` snippet); it owns the backdrop and brand lockup, so the page holds only the form. Password inputs use the shared `password-field.svelte`, and new-password forms show `password-checks.svelte` for their live requirements.

### Parts

Compound parts are imported as `import * as X from '…/index.js'`.

- **App shell:** `routes/(app)/+layout.svelte` (top bar, `main`, `ConfirmDialog`), `nav-progress.svelte` (thin `bg-primary` bar that creeps towards 90% while a navigation or reload takes over 150 ms, then fills and fades), `top-bar.svelte` (sticky navigation, `h-topbar`) and `brand-mark.svelte` (the logo tile; use it, never an emoji). The admin health pill reads `#lib/health.svelte.js` (`loadHealth(fresh)`, `verdictPill`), which System status shares. Height tokens in `layout.css`: `--spacing-topbar` (bar) and `--spacing-anchor` (bar + pill band); anything sticky below the bar uses `top-topbar`, and anchor targets use `scroll-mt-anchor`. Top-bar links reuse `navPillClass` from `page/pill.ts`.
- **`Page.*`** (`#lib/components/page`): `Root` is the centered page column, the same on every page: `max-w-page` (`--container-page` in `layout.css`), widening at `2xl` to `max-w-page-wide` (`--container-page-wide`). It sits inside the layout's `<main>` (`max-w-6xl`, `2xl:max-w-7xl`), whose width matches the top-bar row in `top-bar.svelte`; change the two together. `Header` takes `divider` for a full-bleed rule when no `SectionNav` follows. Then `Title`, `Description` (repeat it for a meta line such as "Last checked"), `Actions` (the primary "Add …" or "Refresh"), the behavioural `SectionNav`, `TabList` / `Tab` (the same pill band for bits-ui tabs; `Tab` takes `count` and `tone`) and `ActionBar`. The band and pill classes live in `page/pill.ts`, so both bars stay identical. Full-bleed bands rely on `overflow-x-clip` on the layout column in `routes/(app)/+layout.svelte`; keep it.
- **`Section.*`** (`#lib/components/section`): `Root` is a titled card region; give it an `id` for `SectionNav`. `Title` labels the region through `createContext` and can hold badges. Then `Header`, `Description` (repeat it for meta lines), `Actions` (top-right on `sm+`, below on phones), `Toolbar` (bordered filter row), `Content` (`flush` for edge-to-edge rows) and `Footer` (bordered bottom row for totals and pagination).
- **`Rows.*`** (`#lib/components/rows`): one markup that is a table while the card is at least 56rem wide (container query `@4xl`, so a card's own width decides, not the viewport) and bordered mini-cards below that.
  - Parts: `Root columns="<grid template>"`, `Header`/`Head`, `Row` (`inactive` dims it), `Cell` and `Empty`.
  - On mini-cards a `Cell variant="primary"` sits top-left, `actions` top-right, and `field` cells form a two-column grid under their `label` caption.
  - Every page list is `Rows.*`; don't build new pages on `ui/table`.
- **Shared bits:**
  - `StatusPill` (`tone`, `pulse`) and `MetaChip` (bordered chip, muted label, mono value).
  - `StatTile` (`label`, formatted `value`, `size` `sm` in sheets / `lg` in a page summary, hint as `children`).
  - `UserAvatar` (`email`, `size` in px) inside a round `relative overflow-hidden` container: the initial, covered by the user's Gravatar when one exists.
  - `RepoName`: the server `display_name`, never rebuilt from parts, with the namespace muted.
  - `CopyCode`: an inline command with a Copy button.
  - `SegmentedControl` (`bind:value`; `options` with optional `count` / `icon`) and `SearchInput`.
  - `NumberField`.
  - `Empty.*` (`#lib/components/ui/empty`, the dashed card) for empty states; `routes/(app)/+error.svelte` uses it for load errors and admin-only pages.
- **Inline `code` gotcha:** `layout.css` styles every inline `<code>` as a muted chip. Reset it (`bg-transparent p-0 rounded-none text-[length:inherit]`) when the code sits inside another chip. Keep inline elements whose whitespace matters on one line, because Prettier wraps long lines and adds visible spaces; move long class strings into a constant to keep them short.

## Visual Design & Theming (`DESIGN.md`)

- All work in `web/` must follow [DESIGN.md](../docs/DESIGN.md) for both light and dark themes.
- Theme tokens live in `web/src/routes/layout.css` as OKLCH custom properties (warm cream light mode `#fffefb`/`#f8f4f0`/`#201515`, warm espresso dark mode `#201515`/`#2a2320`/`#fffefb`, single `#ff4f00` CTA accent — never pure white, pure black, cool greys, or a second chromatic accent; the `success` / `warning` / `destructive` status hues are allowed only on status indicators, see DESIGN.md › Semantic).
- Typography uses self-hosted `@fontsource-variable/mona-sans` (`font-sans`, `font-display`, sentence-case `font-display font-medium` for `<h1>`, uppercase tracked table headers).
- Shapes use `12px` (`rounded-lg`/`rounded-xl`) for buttons/cards/modals and `6px` (`rounded-sm`) for inputs and small rows.
- Light/dark/system mode is managed by `mode-watcher` (`ModeWatcher` in `web/src/routes/+layout.svelte`, `ThemeToggle` in `web/src/lib/components/theme-toggle.svelte`, pre-paint no-FOUC script in `web/src/app.html`).
- Reuse semantic tokens (`bg-background`, `bg-card`, `text-foreground`, `text-muted-foreground`, `border-border`, `bg-primary`) and aligned `shadcn-svelte` primitives. Style empty and admin-only states with the dashed card container (`Empty.*`).

## Data Loading

Pages await their data in a SvelteKit `load`; there are no skeletons or `loaded` flags.

1. **`+page.ts`:** call `depends(PAGE_DATA)` and fetch with `get<T>(fetch, path)` from `#lib/api.js` (the `fetch` the load receives; `window.fetch` triggers a SvelteKit warning), in one `Promise.all`. `get` turns a 401 into a redirect to `/login` and any other failure into a SvelteKit error, which `routes/(app)/+error.svelte` shows with Retry. The component reads `let { data }: PageProps = $props()`.
2. **Admin pages:** start the load with `await requireAdmin(parent, '<admin-only copy>')` (`#lib/session.svelte.js`), so no admin endpoint is called for role `user`.
3. **Mutations:** call `reload()` (reruns the page's `load`) after a change; dialogs take `onsaved={reload}`. Row actions use `Busy` (`#lib/busy.svelte.js`): `busy.run(id, fn)` skips a busy id, toasts a failure, then reloads; controls read `busy.has(id)`. Local copies of `data` that a page edits use a writable `$derived(data.x)`.
4. **Filters:** list filters that change the request live in the URL. Parse them in `load` (`oneOf`, `positiveInt` from `#lib/params.js`; invalid values fall back to the default) and change them with `setParams({ key: value | null })`, which drops defaults from the URL. Search boxes and in-card segment filters stay local `$state`.
5. **Pending UI:** `loading.active` (`#lib/loading.svelte.js`) is true during a navigation or a `reload()`. While it is, `NavProgress` shows and the `(app)` layout dims `main`, so pages need no loading UI of their own; a Refresh button just calls `reload()` and spins on `loading.active`. Background polls call `invalidate(PAGE_DATA)` directly so they stay silent.

## Verification

- Run `pnpm -C web check` (must report 0 errors) and `pnpm -C web build` before Rust SPA tests or release builds.
- Do not run headless browser automation against the dashboard (see root [AGENTS.md](../AGENTS.md)); verify UI changes via code inspection, `pnpm -C web check`, and curl against `/api/v1/*`.

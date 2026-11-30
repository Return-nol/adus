<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { BarChart } from 'layerchart';
	import { DateFormatter } from '@internationalized/date';
	import type { DateRange } from 'bits-ui';
	import { api, ApiError } from '#lib/api.js';
	import * as Page from '#lib/components/page/index.js';
	import RepoName from '#lib/components/repo-name.svelte';
	import { compact, count } from '#lib/components/reviews/review.js';
	import * as Rows from '#lib/components/rows/index.js';
	import RowsSkeleton from '#lib/components/rows-skeleton.svelte';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import StatTile from '#lib/components/stat-tile.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import {
		breakdownColumns,
		breakdownCount,
		breakdownHeaders,
		breakdownLabel,
		isoDay,
		presets,
		sameDay,
		thisMonth,
		type BreakdownBy,
		type BreakdownRow,
		type Daily
	} from '#lib/components/usage/usage.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Chart from '#lib/components/ui/chart/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import { RangeCalendar } from '#lib/components/ui/range-calendar/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { cn } from '#lib/utils.js';
	import RiCalendarLine from 'remixicon-svelte/icons/calendar-line';
	import RiRefreshLine from 'remixicon-svelte/icons/refresh-line';

	const df = new DateFormatter('en-US', { dateStyle: 'medium', timeZone: 'UTC' });
	const percent = new Intl.NumberFormat(undefined, { style: 'percent', maximumFractionDigits: 1 });
	const byOptions = (['repository', 'provider', 'key', 'model'] as const).map((value) => ({
		value,
		label: breakdownLabel[value]
	}));

	const chartConfig = {
		input_tokens: { label: 'Input', color: 'var(--chart-2)' },
		output_tokens: { label: 'Output', color: 'var(--chart-1)' }
	} satisfies Chart.ChartConfig;
	const series = [
		{ key: 'input_tokens', label: 'Input', color: chartConfig.input_tokens.color },
		{ key: 'output_tokens', label: 'Output', color: chartConfig.output_tokens.color }
	];

	// API responses are only ever reassigned, never mutated: `$state.raw` skips the proxy.
	let range = $state.raw<DateRange>(thisMonth());
	let by = $state<BreakdownBy>('repository');
	let daily = $state.raw<Daily[]>([]);
	let rows = $state.raw<BreakdownRow[]>([]);
	let query = $state('');
	let pickerOpen = $state(false);
	// False until the first load finishes; later reloads keep showing the current data.
	let loaded = $state(false);
	let loadError = $state(false);
	let dailyBusy = $state(false);
	let rowsBusy = $state(false);

	const from = $derived(range.start ? isoDay(range.start) : null);
	const to = $derived(range.end ? isoDay(range.end) : null);
	const rangeQuery = $derived(from && to ? `from=${from}&to=${to}` : null);

	const totals = $derived(
		daily.reduce(
			(t, d) => ({
				input: t.input + d.input_tokens,
				output: t.output + d.output_tokens,
				cache: t.cache + d.cache_read_tokens,
				calls: t.calls + d.calls,
				failed: t.failed + d.failed_calls
			}),
			{ input: 0, output: 0, cache: 0, calls: 0, failed: 0 }
		)
	);
	const empty = $derived(totals.calls === 0 && totals.input + totals.output === 0);

	const q = $derived(query.trim().toLowerCase());
	const shown = $derived(rows.filter((r) => r.label.toLowerCase().includes(q)));
	const rowsTotal = $derived(rows.reduce((t, r) => t + r.input_tokens + r.output_tokens, 0));
	const activePreset = $derived(
		presets.find((p) => {
			const r = p.range();
			return range.start && range.end && sameDay(r.start, range.start) && sameDay(r.end, range.end);
		})?.label
	);

	/** The numeric columns of a breakdown row, in header order. */
	const figures = (r: BreakdownRow) => [
		{ label: 'Input', value: r.input_tokens },
		{ label: 'Cache read', value: r.cache_read_tokens },
		{ label: 'Output', value: r.output_tokens },
		{ label: 'Total', value: r.input_tokens + r.output_tokens },
		{ label: 'Calls', value: r.calls }
	];

	function fail(e: unknown) {
		toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
	}

	// A slower older response never overwrites a newer one.
	let dailySeq = 0;
	async function loadDaily() {
		if (!rangeQuery) return;
		const mine = ++dailySeq;
		dailyBusy = true;
		try {
			const d = await api<Daily[]>('GET', `/usage/daily?${rangeQuery}`);
			if (mine !== dailySeq) return;
			daily = d;
			loadError = false;
		} catch (e) {
			if (mine !== dailySeq) return;
			loadError = !loaded;
			fail(e);
		}
		dailyBusy = false;
		loaded = true;
	}

	let rowsSeq = 0;
	async function loadRows() {
		if (!rangeQuery) return;
		const mine = ++rowsSeq;
		rowsBusy = true;
		try {
			const r = await api<BreakdownRow[]>('GET', `/usage/breakdown?${rangeQuery}&by=${by}`);
			if (mine !== rowsSeq) return;
			rows = r;
		} catch (e) {
			if (mine === rowsSeq) fail(e);
		}
		if (mine === rowsSeq) rowsBusy = false;
	}

	function reload() {
		loadDaily();
		loadRows();
	}

	/** The calendar reports a half-picked range (start only) too; load once both ends are set. */
	function setRange(next: DateRange | undefined) {
		range = next ?? { start: undefined, end: undefined };
		if (range.start && range.end) {
			pickerOpen = false;
			reload();
		}
	}

	function setBy(next: BreakdownBy) {
		by = next;
		query = '';
		loadRows();
	}

	onMount(reload);
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>Token usage</Page.Title>
		<Page.Description>
			Tokens and LLM calls spent on reviews per UTC day, and where they went: by repository,
			provider, key or model.
		</Page.Description>
		<Page.Actions>
			<Popover.Root bind:open={pickerOpen}>
				<Popover.Trigger>
					{#snippet child({ props })}
						<Button
							{...props}
							variant="outline"
							class="min-w-60 justify-start font-normal tabular-nums"
							aria-label="Date range"
						>
							<RiCalendarLine class="text-muted-foreground" />
							{#if range.start && range.end}
								{df.format(range.start.toDate('UTC'))} – {df.format(range.end.toDate('UTC'))}
							{:else if range.start}
								{df.format(range.start.toDate('UTC'))} – …
							{:else}
								<span class="text-muted-foreground">Pick a date range</span>
							{/if}
						</Button>
					{/snippet}
				</Popover.Trigger>
				<Popover.Content class="flex w-auto flex-col p-0 sm:flex-row" align="end">
					<div
						class="flex gap-1 overflow-x-auto border-b border-border p-2 sm:flex-col sm:border-r sm:border-b-0"
						role="group"
						aria-label="Quick ranges"
					>
						{#each presets as p (p.label)}
							<Button
								variant="ghost"
								size="sm"
								class={cn(
									'shrink-0 justify-start',
									activePreset === p.label && 'bg-muted text-foreground'
								)}
								aria-pressed={activePreset === p.label}
								onclick={() => setRange(p.range())}
							>
								{p.label}
							</Button>
						{/each}
					</div>
					<RangeCalendar bind:value={() => range, setRange} numberOfMonths={2} maxDays={366} />
				</Popover.Content>
			</Popover.Root>
			<Button
				variant="outline"
				size="icon"
				aria-label="Refresh"
				title="Refresh"
				disabled={!loaded || dailyBusy || rowsBusy}
				onclick={reload}
			>
				<RiRefreshLine class={cn((dailyBusy || rowsBusy) && loaded && 'animate-spin')} />
			</Button>
		</Page.Actions>
	</Page.Header>

	{#if loadError}
		<Empty.Root>
			<Empty.Header>
				<Empty.Title>Could not load token usage</Empty.Title>
				<Empty.Description>Check that the server is running, then try again.</Empty.Description>
			</Empty.Header>
			<Empty.Content>
				<Button variant="outline" size="sm" onclick={reload}>Retry</Button>
			</Empty.Content>
		</Empty.Root>
	{:else}
		<div class="grid grid-cols-1 gap-6" aria-busy={!loaded || dailyBusy || rowsBusy}>
			{#if !loaded}<span class="sr-only" role="status">Loading token usage…</span>{/if}

			<!-- Totals for the range. -->
			<section aria-label="Totals" class="grid grid-cols-2 gap-3 lg:grid-cols-4">
				{#if !loaded}
					{#each ['Total tokens', 'Input', 'Output', 'LLM calls'] as label (label)}
						<div class="rounded-lg border border-border bg-background p-4" aria-hidden="true">
							<Skeleton class="h-3.5 w-20" />
							<Skeleton class="mt-2 h-6 w-24" />
							<Skeleton class="mt-2 h-3 w-28" />
						</div>
					{/each}
				{:else}
					<StatTile
						size="lg"
						label="Total tokens"
						value={compact(totals.input + totals.output)}
						title={count(totals.input + totals.output)}
					>
						Input and output combined
					</StatTile>
					<StatTile
						size="lg"
						label="Input"
						value={compact(totals.input)}
						title={count(totals.input)}
					>
						{#if totals.input > 0}
							{percent.format(totals.cache / totals.input)} read from cache
						{:else}
							No cache reads
						{/if}
					</StatTile>
					<StatTile
						size="lg"
						label="Output"
						value={compact(totals.output)}
						title={count(totals.output)}
					>
						{#if totals.calls > 0}
							≈ {compact(Math.round(totals.output / totals.calls))} per call
						{:else}
							No calls yet
						{/if}
					</StatTile>
					<StatTile size="lg" label="LLM calls" value={count(totals.calls)}>
						{#if totals.failed > 0}
							<StatusPill tone="danger">{count(totals.failed)} failed</StatusPill>
						{:else}
							No failed calls
						{/if}
					</StatTile>
				{/if}
			</section>

			<!-- Tokens per day. -->
			<Section.Root>
				<Section.Header>
					<Section.Title>Tokens per day</Section.Title>
					<Section.Description>Input and output tokens per UTC day, stacked.</Section.Description>
					<Section.Actions class="flex items-center gap-3 text-xs text-muted-foreground">
						{#each series as s (s.key)}
							<span class="inline-flex items-center gap-1.5">
								<span
									class="size-2.5 rounded-sm"
									style:background-color={s.color}
									aria-hidden="true"
								></span>
								{s.label}
							</span>
						{/each}
					</Section.Actions>
				</Section.Header>
				<Section.Content class={cn('transition-opacity', dailyBusy && loaded && 'opacity-60')}>
					{#if !loaded}
						<Skeleton class="h-64 w-full rounded-lg" />
					{:else if empty}
						<div
							class="flex h-64 items-center justify-center rounded-lg border border-dashed border-border text-center text-xs text-muted-foreground"
						>
							No LLM calls in this range.
						</div>
					{:else}
						<Chart.Container config={chartConfig} class="aspect-auto h-64 w-full">
							<BarChart
								data={daily}
								x="date"
								axis="x"
								{series}
								seriesLayout="stack"
								props={{ xAxis: { format: (d: string) => d.slice(5), ticks: 8 } }}
							>
								{#snippet tooltip()}
									<Chart.Tooltip />
								{/snippet}
							</BarChart>
						</Chart.Container>
					{/if}
				</Section.Content>
			</Section.Root>

			<!-- Breakdown by one dimension. -->
			<Section.Root>
				<Section.Header>
					<Section.Title>Breakdown</Section.Title>
					<Section.Description>
						Where the tokens went in this range, largest first.
					</Section.Description>
				</Section.Header>
				<Section.Toolbar
					class="flex flex-col gap-2.5 sm:flex-row sm:items-center sm:justify-between"
				>
					{#if loaded}
						<SegmentedControl
							bind:value={() => by, setBy}
							options={byOptions}
							class="max-w-full overflow-x-auto"
							aria-label="Break down by"
						/>
						<div class="flex items-center justify-between gap-2.5">
							<SearchInput
								bind:value={query}
								class="sm:w-52"
								placeholder={`Filter ${breakdownLabel[by].toLowerCase()}…`}
								aria-label={`Filter by ${breakdownLabel[by].toLowerCase()}`}
							/>
							<span class="text-xs whitespace-nowrap text-muted-foreground" aria-live="polite">
								{shown.length} of {rows.length}
							</span>
						</div>
					{:else}
						<Skeleton class="h-8 w-80 max-w-full rounded-lg" />
						<Skeleton class="h-9 w-full rounded-sm sm:w-52" />
					{/if}
				</Section.Toolbar>
				<Section.Content flush class={cn('transition-opacity', rowsBusy && loaded && 'opacity-60')}>
					{#if !loaded}
						<RowsSkeleton
							columns={breakdownColumns}
							headers={[breakdownLabel[by], ...breakdownHeaders]}
						/>
					{:else}
						<Rows.Root columns={breakdownColumns} aria-label={`Usage by ${breakdownLabel[by]}`}>
							<Rows.Header>
								<Rows.Head>{breakdownLabel[by]}</Rows.Head>
								{#each breakdownHeaders as h (h)}
									<Rows.Head class={h === 'Share' ? undefined : 'text-right'}>{h}</Rows.Head>
								{/each}
							</Rows.Header>
							{#each shown as r (r.id ?? r.label)}
								{@const total = r.input_tokens + r.output_tokens}
								{@const share = rowsTotal > 0 ? total / rowsTotal : 0}
								<Rows.Row>
									<Rows.Cell variant="primary" class="col-span-2 @4xl:col-span-1">
										{#if by === 'repository' && r.id}
											<RepoName name={r.label} />
										{:else}
											<span
												class={cn(
													'truncate text-[13px] font-medium',
													by === 'model' && 'font-mono text-[12.5px]',
													!r.id && by !== 'model' && 'text-muted-foreground italic'
												)}
												title={r.label}
											>
												{r.label}
											</span>
										{/if}
									</Rows.Cell>
									<Rows.Cell label="Share" class="col-span-2 @4xl:col-span-1">
										<div class="flex w-full items-center gap-2">
											<div
												class="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-muted"
												role="meter"
												aria-label={`Share of tokens: ${r.label}`}
												aria-valuemin={0}
												aria-valuemax={100}
												aria-valuenow={Math.round(share * 100)}
											>
												<div
													class="h-full rounded-full bg-primary"
													style:width={`${share * 100}%`}
												></div>
											</div>
											<span class="w-11 text-right font-mono text-[11px] text-muted-foreground">
												{percent.format(share)}
											</span>
										</div>
									</Rows.Cell>
									{#each figures(r) as f (f.label)}
										<Rows.Cell label={f.label} class="@4xl:justify-end">
											<span
												class={cn(
													'font-mono text-xs tabular-nums',
													f.label === 'Total'
														? 'font-semibold text-foreground'
														: 'text-muted-foreground'
												)}
												title={count(f.value)}
											>
												{f.label === 'Calls' ? count(f.value) : compact(f.value)}
											</span>
										</Rows.Cell>
									{/each}
								</Rows.Row>
							{:else}
								<Rows.Empty>
									{rows.length === 0 ? 'No usage in this range.' : 'Nothing matches the filter.'}
								</Rows.Empty>
							{/each}
						</Rows.Root>
					{/if}
				</Section.Content>
				{#if loaded && rows.length > 0}
					<Section.Footer
						class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground"
					>
						<span>{breakdownCount(by, rows.length)}</span>
						<span class="font-mono tabular-nums" title={count(rowsTotal)}>
							{compact(rowsTotal)} tokens in total
						</span>
					</Section.Footer>
				{/if}
			</Section.Root>
		</div>
	{/if}
</Page.Root>

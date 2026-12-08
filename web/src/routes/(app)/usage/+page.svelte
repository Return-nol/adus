<script lang="ts">
	import { BarChart } from 'layerchart';
	import { DateFormatter } from '@internationalized/date';
	import type { DateRange } from 'bits-ui';
	import { reload } from '#lib/api.js';
	import { loading } from '#lib/loading.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import RepoName from '#lib/components/repo-name.svelte';
	import { compact, count } from '#lib/components/reviews/review.js';
	import * as Rows from '#lib/components/rows/index.js';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import StatTile from '#lib/components/stat-tile.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import PricingSheet from '#lib/components/usage/pricing-sheet.svelte';
	import {
		breakdownColumns,
		breakdownCount,
		breakdownHeaders,
		breakdownLabel,
		formatUsd,
		formatUsdExact,
		isoDay,
		presets,
		sameDay,
		thisMonth,
		type BreakdownBy,
		type BreakdownRow
	} from '#lib/components/usage/usage.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Chart from '#lib/components/ui/chart/index.js';
	import * as Popover from '#lib/components/ui/popover/index.js';
	import { RangeCalendar } from '#lib/components/ui/range-calendar/index.js';
	import { cn } from '#lib/utils.js';
	import RiCalendarLine from 'remixicon-svelte/icons/calendar-line';
	import RiRefreshLine from 'remixicon-svelte/icons/refresh-line';
	import { setParams } from '#lib/params.js';
	import type { PageProps } from './$types';

	const df = new DateFormatter('en-US', { dateStyle: 'medium', timeZone: 'UTC' });
	const percent = new Intl.NumberFormat(undefined, { style: 'percent', maximumFractionDigits: 1 });
	const byOptions = (['repository', 'provider', 'key', 'model'] as const).map((value) => ({
		value,
		label: breakdownLabel[value]
	}));

	const chartModeOptions = [
		{ value: 'tokens' as const, label: 'Tokens' },
		{ value: 'cost' as const, label: 'Cost' }
	];
	const tokenChartConfig = {
		input_tokens: { label: 'Input', color: 'var(--chart-2)' },
		output_tokens: { label: 'Output', color: 'var(--chart-1)' }
	} satisfies Chart.ChartConfig;
	const costChartConfig = {
		cost_usd: { label: 'Est. cost (USD)', color: 'var(--chart-1)' }
	} satisfies Chart.ChartConfig;
	const tokenSeries = [
		{ key: 'input_tokens', label: 'Input', color: tokenChartConfig.input_tokens.color },
		{ key: 'output_tokens', label: 'Output', color: tokenChartConfig.output_tokens.color }
	];
	const costSeries = [
		{ key: 'cost_usd', label: 'Est. cost (USD)', color: costChartConfig.cost_usd.color }
	];

	let { data }: PageProps = $props();
	// Writable: the calendar holds a half-picked range here until both ends are set.
	let range = $derived<DateRange>(data.range);
	const by = $derived(data.by);
	const daily = $derived(data.daily);
	const rows = $derived(data.rows);
	let query = $state('');
	let pickerOpen = $state(false);
	let pricingOpen = $state(false);
	let chartMode = $state<'tokens' | 'cost'>('tokens');

	const activeChartConfig = $derived(chartMode === 'tokens' ? tokenChartConfig : costChartConfig);
	const activeSeries = $derived(chartMode === 'tokens' ? tokenSeries : costSeries);
	const chartData = $derived(
		daily.map((d) => ({
			...d,
			cost_usd: d.estimated_cost_usd ?? 0
		}))
	);

	const totals = $derived(
		daily.reduce(
			(t, d) => ({
				input: t.input + d.input_tokens,
				output: t.output + d.output_tokens,
				cache: t.cache + d.cache_read_tokens,
				calls: t.calls + d.calls,
				failed: t.failed + d.failed_calls,
				cost: t.cost + (d.estimated_cost_usd ?? 0),
				hasPriced: t.hasPriced || d.estimated_cost_usd !== null,
				unpricedTokens: t.unpricedTokens + d.unpriced_tokens
			}),
			{
				input: 0,
				output: 0,
				cache: 0,
				calls: 0,
				failed: 0,
				cost: 0,
				hasPriced: false,
				unpricedTokens: 0
			}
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
	const figures = (r: BreakdownRow) => {
		const costCell =
			r.estimated_cost_usd === null
				? { display: '—', title: undefined }
				: r.unpriced_tokens > 0
					? {
							display: `${formatUsd(r.estimated_cost_usd)}*`,
							title: `Partial — excludes ${count(r.unpriced_tokens)} unpriced tokens (${formatUsdExact(r.estimated_cost_usd)})`
						}
					: {
							display: formatUsd(r.estimated_cost_usd),
							title: formatUsdExact(r.estimated_cost_usd)
						};

		return [
			{ label: 'Input', display: compact(r.input_tokens), title: count(r.input_tokens) },
			{
				label: 'Cache read',
				display: compact(r.cache_read_tokens),
				title: count(r.cache_read_tokens)
			},
			{ label: 'Output', display: compact(r.output_tokens), title: count(r.output_tokens) },
			{
				label: 'Total',
				display: compact(r.input_tokens + r.output_tokens),
				title: count(r.input_tokens + r.output_tokens),
				emphasize: true
			},
			{ label: 'Est. cost', ...costCell },
			{ label: 'Calls', display: count(r.calls), title: count(r.calls) }
		];
	};

	/** The calendar reports a half-picked range (start only) too; load once both ends are set. */
	function setRange(next: DateRange | undefined) {
		range = next ?? { start: undefined, end: undefined };
		const { start, end } = range;
		if (start && end) {
			pickerOpen = false;
			const month = thisMonth();
			const isDefault = sameDay(start, month.start) && sameDay(end, month.end);
			setParams({ from: isDefault ? null : isoDay(start), to: isDefault ? null : isoDay(end) });
		}
	}

	function setBy(next: BreakdownBy) {
		query = '';
		setParams({ by: next === 'repository' ? null : next });
	}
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
			<Button variant="outline" onclick={() => (pricingOpen = true)}>Model pricing</Button>
			<Button
				variant="outline"
				size="icon"
				aria-label="Refresh"
				title="Refresh"
				disabled={loading.active}
				onclick={reload}
			>
				<RiRefreshLine class={cn(loading.active && 'animate-spin')} />
			</Button>
		</Page.Actions>
	</Page.Header>

	<div class="grid grid-cols-1 gap-6">
		<!-- Totals for the range. -->
		<section aria-label="Totals" class="grid grid-cols-2 gap-3 lg:grid-cols-5">
			<StatTile
				size="lg"
				label="Total tokens"
				value={compact(totals.input + totals.output)}
				title={count(totals.input + totals.output)}
			>
				Input and output combined
			</StatTile>
			<StatTile size="lg" label="Input" value={compact(totals.input)} title={count(totals.input)}>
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
			<StatTile
				size="lg"
				label="Estimated cost"
				value={totals.hasPriced ? formatUsd(totals.cost) : '—'}
				title={totals.hasPriced ? formatUsdExact(totals.cost) : undefined}
			>
				{#if totals.unpricedTokens > 0 && totals.hasPriced}
					<span class="inline-flex flex-wrap items-center gap-1.5">
						<StatusPill tone="warning">Partial</StatusPill>
						<span>{compact(totals.unpricedTokens)} unpriced</span>
					</span>
				{:else if !totals.hasPriced && totals.input + totals.output > 0}
					No model rates configured
				{:else}
					Based on current rates
				{/if}
			</StatTile>
		</section>

		<!-- Tokens or cost per day. -->
		<Section.Root>
			<Section.Header>
				<Section.Title>
					{chartMode === 'tokens' ? 'Tokens per day' : 'Estimated cost per day'}
				</Section.Title>
				<Section.Description>
					{chartMode === 'tokens'
						? 'Input and output tokens per UTC day, stacked.'
						: 'Estimated USD cost per UTC day based on current model rates.'}
				</Section.Description>
				<Section.Actions class="flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
					{#each activeSeries as s (s.key)}
						<span class="inline-flex items-center gap-1.5">
							<span class="size-2.5 rounded-sm" style:background-color={s.color} aria-hidden="true"
							></span>
							{s.label}
						</span>
					{/each}
					<SegmentedControl
						bind:value={chartMode}
						options={chartModeOptions}
						aria-label="Chart metric"
					/>
				</Section.Actions>
			</Section.Header>
			<Section.Content>
				{#if empty}
					<div
						class="flex h-64 items-center justify-center rounded-lg border border-dashed border-border text-center text-xs text-muted-foreground"
					>
						No LLM calls in this range.
					</div>
				{:else}
					<Chart.Container config={activeChartConfig} class="aspect-auto h-64 w-full">
						<BarChart
							data={chartData}
							x="date"
							axis="x"
							series={activeSeries}
							seriesLayout={chartMode === 'tokens' ? 'stack' : 'group'}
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
			<Section.Toolbar class="flex flex-col gap-2.5 sm:flex-row sm:items-center sm:justify-between">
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
			</Section.Toolbar>
			<Section.Content flush>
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
											f.emphasize ? 'font-semibold text-foreground' : 'text-muted-foreground'
										)}
										title={f.title}
									>
										{f.display}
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
			</Section.Content>
			{#if rows.length > 0}
				<Section.Footer
					class="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground"
				>
					<span>{breakdownCount(by, rows.length)}</span>
					<div class="flex flex-wrap items-center gap-3 font-mono tabular-nums">
						<span title={count(rowsTotal)}>{compact(rowsTotal)} tokens in total</span>
						<span aria-hidden="true" class="text-border">·</span>
						<span
							title={totals.hasPriced
								? totals.unpricedTokens > 0
									? `Partial — excludes ${count(totals.unpricedTokens)} unpriced tokens (${formatUsdExact(totals.cost)})`
									: formatUsdExact(totals.cost)
								: undefined}
						>
							{totals.hasPriced
								? `${formatUsd(totals.cost)}${totals.unpricedTokens > 0 ? '*' : ''}`
								: '—'} est. cost
						</span>
					</div>
				</Section.Footer>
			{/if}
		</Section.Root>
	</div>
</Page.Root>

<PricingSheet bind:open={pricingOpen} onchanged={reload} />

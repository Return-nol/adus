<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import * as Page from '#lib/components/page/index.js';
	import RepoName from '#lib/components/repo-name.svelte';
	import {
		ago,
		compact,
		count,
		duration,
		fullDate,
		reviewStatuses,
		statusMeta,
		statusNote,
		triggerLabel,
		type Review,
		type ReviewPage,
		type ReviewStatus
	} from '#lib/components/reviews/review.js';
	import ReviewSheet from '#lib/components/reviews/review-sheet.svelte';
	import * as Rows from '#lib/components/rows/index.js';
	import RowsSkeleton from '#lib/components/rows-skeleton.svelte';
	import * as Section from '#lib/components/section/index.js';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { cn, safeHttpUrl } from '#lib/utils.js';
	import RiExternalLinkLine from 'remixicon-svelte/icons/external-link-line';
	import RiRefreshLine from 'remixicon-svelte/icons/refresh-line';

	type Repo = { id: string; display_name: string };

	const ALL = 'all';
	const PER_PAGE = 20;
	const REFRESH_MS = 15_000;
	/** Repository / PR, trigger, status, comments, tokens, started / duration. */
	const columns = 'minmax(0,1fr) 8rem 11rem 5.5rem 9rem 9.5rem';
	const headers = ['Repository / PR', 'Trigger', 'Status', 'Comments', 'Tokens', 'Started'];

	// API responses are only ever reassigned, never mutated: `$state.raw` skips the proxy.
	let repos = $state.raw<Repo[]>([]);
	let items = $state.raw<Review[]>([]);
	let total = $state(0);
	let skipped = $state(0);
	let repoFilter = $state(ALL);
	let statusFilter = $state<ReviewStatus | typeof ALL>(ALL);
	let hideSkipped = $state(false);
	let page = $state(1);
	let loaded = $state(false);
	let loadError = $state(false);
	let refreshing = $state(false);
	let selected = $state.raw<Review | null>(null);
	let sheetOpen = $state(false);

	const pages = $derived(Math.max(1, Math.ceil(total / PER_PAGE)));
	const filtered = $derived(repoFilter !== ALL || statusFilter !== ALL || hideSkipped);
	const repoLabel = $derived(
		repos.find((r) => r.id === repoFilter)?.display_name ?? 'All repositories'
	);
	const range = $derived(
		total === 0
			? 'No reviews'
			: `Showing ${(page - 1) * PER_PAGE + 1}–${(page - 1) * PER_PAGE + items.length} of ${count(total)} ${total === 1 ? 'review' : 'reviews'}`
	);
	const active = $derived(items.some((r) => r.status === 'queued' || r.status === 'running'));

	function fail(e: unknown) {
		toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
	}

	// Only the newest request may write results, so a slow response for a previous filter is dropped.
	// A failed background refresh keeps the current rows and toasts once until a refresh succeeds;
	// only a foreground failure swaps the list for the error card.
	let seq = 0;
	let refreshFailing = false;
	async function load(background = false) {
		const mine = ++seq;
		const params = new URLSearchParams({ page: String(page), per_page: String(PER_PAGE) });
		if (repoFilter !== ALL) params.set('repository_id', repoFilter);
		if (statusFilter !== ALL) params.set('status', statusFilter);
		else if (hideSkipped) params.set('hide_skipped', 'true');
		try {
			const res = await api<ReviewPage>('GET', `/reviews?${params}`);
			if (mine !== seq) return;
			items = res.items;
			total = res.total;
			skipped = res.skipped;
			loadError = false;
			refreshFailing = false;
			// The list shrank under us (e.g. filtered by `running`): jump to the last page.
			if (page > pages && total > 0) {
				page = pages;
				reload();
				return;
			}
		} catch (e) {
			if (mine !== seq) return;
			if (!background) {
				loadError = true;
				fail(e);
			} else if (!refreshFailing) {
				refreshFailing = true;
				fail(e);
			}
		}
		loaded = true;
	}

	/** A filter or the page changed: show the skeleton until the new rows arrive. */
	function reload() {
		loaded = false;
		items = [];
		load();
	}

	function setFilter(apply: () => void) {
		apply();
		page = 1;
		reload();
	}

	function goTo(next: number) {
		page = next;
		reload();
	}

	async function refresh() {
		refreshing = true;
		await load(true);
		refreshing = false;
	}

	function resetFilters() {
		setFilter(() => {
			repoFilter = ALL;
			statusFilter = ALL;
			hideSkipped = false;
		});
	}

	function openDetails(r: Review) {
		selected = r;
		sheetOpen = true;
	}

	onMount(() => {
		load();
		api<Repo[]>('GET', '/repositories').then((r) => (repos = r), fail);
	});

	// Poll only while something is still queued or running; the cleanup also runs on page destroy.
	$effect(() => {
		if (!active) return;
		const timer = setInterval(() => load(true), REFRESH_MS);
		return () => clearInterval(timer);
	});
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>Reviews</Page.Title>
		<Page.Description>
			Audit automated and manual pull request reviews, token usage, and failures.
		</Page.Description>
		<Page.Actions>
			<Button variant="outline" disabled={!loaded || refreshing} onclick={refresh}>
				<RiRefreshLine class={cn(refreshing && 'animate-spin')} /> Refresh
			</Button>
		</Page.Actions>
	</Page.Header>

	{#if loadError}
		<Empty.Root>
			<Empty.Header>
				<Empty.Title>Could not load reviews</Empty.Title>
				<Empty.Description>Check that the server is running, then try again.</Empty.Description>
			</Empty.Header>
			<Empty.Content>
				<Button variant="outline" size="sm" onclick={() => reload()}>Retry</Button>
			</Empty.Content>
		</Empty.Root>
	{:else}
		<Section.Root>
			<Section.Title class="sr-only">Review history</Section.Title>
			<Section.Toolbar class="flex flex-col gap-2.5 lg:flex-row lg:items-center lg:justify-between">
				<div class="grid grid-cols-1 gap-2.5 sm:grid-cols-[minmax(0,1fr)_10rem_auto]">
					<Select.Root
						type="single"
						bind:value={() => repoFilter, (v) => setFilter(() => (repoFilter = v))}
					>
						<Select.Trigger class="w-full lg:w-64" aria-label="Repository">
							<span class="truncate">{repoLabel}</span>
						</Select.Trigger>
						<Select.Content>
							<Select.Item value={ALL} label="All repositories">All repositories</Select.Item>
							{#each repos as r (r.id)}
								<Select.Item value={r.id} label={r.display_name}>{r.display_name}</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
					<Select.Root
						type="single"
						bind:value={
							() => statusFilter,
							(v) => setFilter(() => (statusFilter = v as ReviewStatus | typeof ALL))
						}
					>
						<Select.Trigger class="w-full" aria-label="Status">
							{statusFilter === ALL ? 'All statuses' : statusMeta[statusFilter].label}
						</Select.Trigger>
						<Select.Content>
							<Select.Item value={ALL} label="All statuses">All statuses</Select.Item>
							{#each reviewStatuses as s (s)}
								<Select.Item value={s} label={statusMeta[s].label}>
									{statusMeta[s].label}
								</Select.Item>
							{/each}
						</Select.Content>
					</Select.Root>
					<!-- A status filter already picks one status, so the toggle has nothing to hide then. -->
					<label
						class={cn(
							'flex h-9 items-center justify-between gap-2.5 rounded-sm border border-input bg-background px-3 select-none sm:justify-start',
							statusFilter !== ALL ? 'opacity-50' : 'cursor-pointer hover:bg-muted/40'
						)}
					>
						<span class="flex items-center gap-2">
							<Switch
								size="sm"
								disabled={statusFilter !== ALL}
								bind:checked={() => hideSkipped, (v) => setFilter(() => (hideSkipped = v))}
							/>
							<span class="text-[12.5px] font-medium text-foreground">Hide skipped</span>
						</span>
						<span
							class="rounded-full border border-border bg-muted px-1.5 font-mono text-[11px] text-muted-foreground"
							aria-label={`${skipped} skipped`}
						>
							{count(skipped)}
						</span>
					</label>
				</div>
				<span class="text-xs whitespace-nowrap text-muted-foreground" aria-live="polite">
					{loaded ? range : 'Loading…'}
				</span>
			</Section.Toolbar>

			<Section.Content flush>
				{#if !loaded}
					<span class="sr-only" role="status">Loading…</span>
					<RowsSkeleton {columns} {headers} actions="Status" rows={8} />
				{:else}
					<Rows.Root {columns} aria-label="Reviews">
						<Rows.Header>
							{#each headers as h, i (h)}
								<Rows.Head class={cn(i >= 3 && 'text-right')}>{h}</Rows.Head>
							{/each}
						</Rows.Header>
						{#each items as r (r.id)}
							{@const meta = statusMeta[r.status]}
							{@const note = statusNote(r)}
							{@const took = duration(r)}
							{@const url = safeHttpUrl(r.pr_url)}
							{@const tokens = r.input_tokens + r.output_tokens}
							<!-- The row opens the details; links and buttons inside keep their own action. -->
							<Rows.Row
								class={cn('cursor-pointer', r.status === 'skipped' && 'opacity-70')}
								onclick={(e) => {
									if (!(e.target as HTMLElement).closest('a, button')) openDetails(r);
								}}
							>
								<Rows.Cell variant="primary" class="@4xl:py-3">
									<div class="flex min-w-0 flex-col items-start gap-0.5">
										<button
											type="button"
											class="max-w-full min-w-0 rounded-sm text-left hover:underline focus-visible:ring-3 focus-visible:ring-ring/25 focus-visible:outline-none"
											aria-label={`Details: ${r.repository.name} #${r.pr_number}`}
											onclick={() => openDetails(r)}
										>
											<RepoName name={r.repository.name} class="block text-xs" />
										</button>
										{#if url}
											<a
												href={url}
												target="_blank"
												rel="noopener noreferrer"
												class="inline-flex items-center gap-1 font-mono text-[11.5px] font-medium text-primary hover:underline"
											>
												#{r.pr_number}
												<RiExternalLinkLine class="size-3" />
											</a>
										{:else}
											<span class="font-mono text-[11.5px] text-muted-foreground">
												#{r.pr_number}
											</span>
										{/if}
									</div>
								</Rows.Cell>
								<Rows.Cell label="Trigger">
									{#if r.trigger === 'command'}
										<code class="w-fit text-[11px] whitespace-nowrap">{triggerLabel.command}</code>
									{:else}
										<span class="text-xs whitespace-nowrap text-muted-foreground">
											{triggerLabel[r.trigger]}
										</span>
									{/if}
								</Rows.Cell>
								<!-- Top-right on phones; its own column on wide cards. -->
								<Rows.Cell
									variant="actions"
									class="flex-col items-end @4xl:items-start @4xl:justify-center @4xl:gap-1"
								>
									<StatusPill tone={meta.tone} pulse={r.status === 'running'}>
										{meta.label}
									</StatusPill>
									{#if note}
										<span
											class={cn(
												'hidden w-full truncate text-[11px] @4xl:block',
												r.status === 'failed' ? 'text-destructive' : 'text-muted-foreground'
											)}
											title={note}
										>
											{note}
										</span>
									{/if}
								</Rows.Cell>
								<Rows.Cell label="Comments" class="@4xl:justify-end">
									{#if r.status === 'done'}
										<span class="font-mono text-xs font-medium tabular-nums">
											{count(r.comments_posted)}
										</span>
									{:else}
										<span class="text-xs text-muted-foreground">—</span>
									{/if}
								</Rows.Cell>
								<Rows.Cell label="Tokens" class="@4xl:justify-end">
									{#if tokens > 0}
										<span
											class="font-mono text-[11.5px] whitespace-nowrap tabular-nums"
											title={`Input ${count(r.input_tokens)} · Output ${count(r.output_tokens)}`}
										>
											<span class="font-medium">{compact(r.input_tokens)}</span>
											<span class="text-muted-foreground">in ·</span>
											{compact(r.output_tokens)}
											<span class="text-muted-foreground">out</span>
										</span>
									{:else}
										<span class="text-xs text-muted-foreground">—</span>
									{/if}
								</Rows.Cell>
								<Rows.Cell label="Started" class="@4xl:justify-end">
									<span
										class="text-xs whitespace-nowrap text-muted-foreground"
										title={r.started_at ? fullDate(r.started_at) : undefined}
									>
										{r.started_at ? ago(r.started_at) : 'Not started'}
										{#if took}
											<span aria-hidden="true">·</span>
											<span class="font-mono text-[11.5px] text-foreground tabular-nums">
												{took}
											</span>
										{/if}
									</span>
								</Rows.Cell>
							</Rows.Row>
						{:else}
							<Rows.Empty class="space-y-2 py-10">
								{#if filtered}
									<p>No reviews match your current filters.</p>
									<button
										type="button"
										class="font-medium text-primary hover:underline"
										onclick={resetFilters}
									>
										Reset filters
									</button>
								{:else}
									<p>
										No reviews yet. A review runs when a pull request is opened or updated, or when
										someone comments <code>@adudu review</code>.
									</p>
								{/if}
							</Rows.Empty>
						{/each}
					</Rows.Root>
				{/if}
			</Section.Content>

			{#if loaded && total > 0}
				<Section.Footer>
					<span>{range}</span>
					<div class="flex items-center gap-2">
						<span class="mr-1 font-medium text-foreground">Page {page} of {pages}</span>
						<Button variant="outline" size="sm" disabled={page <= 1} onclick={() => goTo(page - 1)}>
							Prev
						</Button>
						<Button
							variant="outline"
							size="sm"
							disabled={page >= pages}
							onclick={() => goTo(page + 1)}
						>
							Next
						</Button>
					</div>
				</Section.Footer>
			{/if}
		</Section.Root>
	{/if}
</Page.Root>

<ReviewSheet bind:open={sheetOpen} review={selected} />

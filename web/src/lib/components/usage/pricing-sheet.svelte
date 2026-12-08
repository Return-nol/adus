<script lang="ts">
	import { untrack } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError, errorMessage, toastError } from '#lib/api.js';
	import SearchInput from '#lib/components/search-input.svelte';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { confirm } from '#lib/confirm.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import { createVirtualizer } from '@tanstack/svelte-virtual';
	import type { PricingCatalog, PricingItem, SyncReport } from './usage.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiEditLine from 'remixicon-svelte/icons/edit-line';
	import RiRefreshLine from 'remixicon-svelte/icons/refresh-line';
	import RiRestartLine from 'remixicon-svelte/icons/restart-line';

	type Segment = 'in_use' | 'custom' | 'all';

	let {
		open = $bindable(false),
		onchanged
	}: {
		open?: boolean;
		onchanged: () => void;
	} = $props();

	const isAdmin = $derived(session.user?.role === 'admin');

	let catalog = $state.raw<PricingCatalog | null>(null);
	let loading = $state(false);
	let loadError = $state('');
	let syncing = $state(false);

	let segment = $state<Segment>('in_use');
	let query = $state('');

	// Inline add / edit form state.
	let formOpen = $state(false);
	let editingExisting = $state(false);
	let saving = $state(false);
	let formError = $state('');
	let modelId = $state('');
	let inputPerM = $state<number | null>(null);
	let outputPerM = $state<number | null>(null);
	let cacheReadPerM = $state<number | null>(null);
	let cacheWritePerM = $state<number | null>(null);

	const syncDateFmt = new Intl.DateTimeFormat('en-US', {
		dateStyle: 'medium',
		timeStyle: 'short',
		timeZone: 'UTC'
	});

	const rateFmt = new Intl.NumberFormat('en-US', {
		style: 'currency',
		currency: 'USD',
		minimumFractionDigits: 2,
		maximumFractionDigits: 4
	});

	const items = $derived(catalog?.items ?? []);

	const segmentOptions = $derived([
		{ value: 'in_use' as const, label: 'In use', count: items.filter((i) => i.in_use).length },
		{
			value: 'custom' as const,
			label: 'Custom',
			count: items.filter((i) => i.source === 'custom').length
		},
		{ value: 'all' as const, label: 'All', count: items.length }
	]);

	const filtered = $derived.by(() => {
		const q = query.trim().toLowerCase();
		return items.filter((item) => {
			if (segment === 'in_use' && !item.in_use) return false;
			if (segment === 'custom' && item.source !== 'custom') return false;
			if (q && !item.model_id.toLowerCase().includes(q)) return false;
			return true;
		});
	});

	// Only the rows in view are rendered: after a catalog sync, All holds thousands of models.
	let listEl = $state<HTMLDivElement | null>(null);
	const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
		count: 0,
		getScrollElement: () => listEl,
		estimateSize: () => 76,
		overscan: 10
	});
	$effect(() => {
		const rows = filtered;
		// Read so the virtualizer picks up the list element once it mounts.
		void listEl;
		// `setOptions` updates the store: read it untracked, or this effect would rerun itself.
		untrack(() => $virtualizer).setOptions({
			count: rows.length,
			getItemKey: (index) => rows[index]?.model_id ?? index
		});
	});

	// The template re-renders before the effect above passes a shorter count: skip stale rows.
	const visibleRows = $derived(
		$virtualizer.getVirtualItems().filter((row) => row.index < filtered.length)
	);

	function setSegment(value: Segment) {
		segment = value;
		scrollToTop();
	}

	function setQuery(value: string) {
		query = value;
		scrollToTop();
	}

	// Also reset the virtualizer's own offset: when an empty filter unmounted the list, it
	// would otherwise restore the old position on the remounted list.
	function scrollToTop() {
		untrack(() => $virtualizer).scrollOffset = 0;
		listEl?.scrollTo({ top: 0 });
	}

	const syncStatusText = $derived.by(() => {
		if (!catalog) return '';
		if (!catalog.last_synced_at) return 'Using built-in catalog';
		const parsed = new Date(catalog.last_synced_at);
		if (Number.isNaN(parsed.getTime())) return 'Using built-in catalog';
		return `Last synced ${syncDateFmt.format(parsed)} UTC`;
	});

	let wasOpen = false;
	let loadSeq = 0;
	$effect(() => {
		if (open && !wasOpen) {
			void loadCatalog();
		}
		wasOpen = open;
	});

	async function loadCatalog() {
		const seq = ++loadSeq;
		loading = true;
		loadError = '';
		try {
			const next = await api<PricingCatalog>('GET', '/usage/pricing');
			if (seq !== loadSeq) return;
			catalog = next;
		} catch (e) {
			if (seq !== loadSeq) return;
			loadError = errorMessage(e);
		} finally {
			if (seq === loadSeq) loading = false;
		}
	}

	async function syncCatalog() {
		syncing = true;
		try {
			const report = await api<SyncReport>('POST', '/usage/pricing/sync');
			const failed: string[] = [];
			if (!report.models_dev.ok) failed.push('models.dev');
			if (!report.openrouter.ok) failed.push('OpenRouter');
			if (failed.length > 0) {
				toast.warning(
					`Synced ${report.total_synced.toLocaleString()} models (${failed.join(' and ')} failed)`
				);
			} else {
				toast.success(`Synced ${report.total_synced.toLocaleString()} models`);
			}
			await loadCatalog();
			onchanged();
		} catch (e) {
			toastError(e);
		} finally {
			syncing = false;
		}
	}

	function openAddForm() {
		editingExisting = false;
		modelId = '';
		inputPerM = null;
		outputPerM = null;
		cacheReadPerM = null;
		cacheWritePerM = null;
		formError = '';
		formOpen = true;
	}

	function openEditForm(item: PricingItem) {
		editingExisting = true;
		modelId = item.model_id;
		inputPerM = item.effective ? item.effective.input_per_m : null;
		outputPerM = item.effective ? item.effective.output_per_m : null;
		cacheReadPerM = item.effective?.cache_read_per_m ?? null;
		cacheWritePerM = item.effective?.cache_write_per_m ?? null;
		formError = '';
		formOpen = true;
	}

	function parseRequiredRate(value: number | null | undefined, label: string): number | string {
		if (value === null || value === undefined) return `${label} rate is required.`;
		if (!Number.isFinite(value) || value < 0 || value > 10_000) {
			return `${label} rate must be a number between 0 and 10,000.`;
		}
		return value;
	}

	function parseOptionalRate(
		value: number | null | undefined,
		label: string
	): number | null | string {
		if (value === null || value === undefined) return null;
		if (!Number.isFinite(value) || value < 0 || value > 10_000) {
			return `${label} rate must be a number between 0 and 10,000.`;
		}
		return value;
	}

	async function submitRate(event: SubmitEvent) {
		event.preventDefault();
		if (saving) return;
		formError = '';

		const cleanId = modelId.trim();
		if (!cleanId || cleanId.length > 200) {
			formError = 'Model ID must be between 1 and 200 characters.';
			return;
		}

		const parsedIn = parseRequiredRate(inputPerM, 'Input');
		if (typeof parsedIn === 'string') {
			formError = parsedIn;
			return;
		}
		const parsedOut = parseRequiredRate(outputPerM, 'Output');
		if (typeof parsedOut === 'string') {
			formError = parsedOut;
			return;
		}
		const parsedCacheR = parseOptionalRate(cacheReadPerM, 'Cache read');
		if (typeof parsedCacheR === 'string') {
			formError = parsedCacheR;
			return;
		}
		const parsedCacheW = parseOptionalRate(cacheWritePerM, 'Cache write');
		if (typeof parsedCacheW === 'string') {
			formError = parsedCacheW;
			return;
		}

		saving = true;
		try {
			await api<PricingItem>('PUT', '/usage/pricing', {
				model_id: cleanId,
				input_per_m: parsedIn,
				output_per_m: parsedOut,
				cache_read_per_m: parsedCacheR,
				cache_write_per_m: parsedCacheW
			});
			formOpen = false;
			toast.success('Rate saved');
			await loadCatalog();
			onchanged();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'validation_error') {
				formError = e.message;
			} else {
				toastError(e);
			}
		} finally {
			saving = false;
		}
	}

	function confirmReset(item: PricingItem) {
		confirm({
			title: 'Reset custom rate?',
			text: item.default_rate
				? `Remove the custom rate for ${item.model_id} and revert to the catalog rate.`
				: `Remove the custom rate for ${item.model_id}. It will become unpriced.`,
			action: 'Reset',
			run: async () => {
				try {
					await api('DELETE', `/usage/pricing?model_id=${encodeURIComponent(item.model_id)}`);
					toast.success('Custom rate reset');
					await loadCatalog();
					onchanged();
				} catch (e) {
					toastError(e);
				}
			}
		});
	}

	function formatRate(value: number | null | undefined): string {
		if (value === null || value === undefined) return '—';
		return rateFmt.format(value);
	}
</script>

<Sheet.Root
	bind:open
	onOpenChange={(next) => {
		if (!next) {
			formOpen = false;
			formError = '';
		}
	}}
>
	<Sheet.Content
		side="right"
		class="gap-0 data-[side=right]:w-full data-[side=right]:sm:max-w-[640px]"
	>
		<Sheet.Header class="shrink-0 border-b border-border/80 px-5 py-4 pr-12">
			<Sheet.Title>Model pricing</Sheet.Title>
			<Sheet.Description>
				Rates in USD per 1M tokens used to estimate review costs.
			</Sheet.Description>
		</Sheet.Header>

		<div class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-5">
			{#if loadError && !catalog}
				<Empty.Root class="shrink-0 py-10">
					<Empty.Header>
						<Empty.Title>Failed to load model pricing</Empty.Title>
						<Empty.Description>{loadError}</Empty.Description>
					</Empty.Header>
					<Empty.Content>
						<Button variant="outline" size="sm" onclick={loadCatalog} disabled={loading}>
							Retry
						</Button>
					</Empty.Content>
				</Empty.Root>
			{:else}
				<!-- Top status bar -->
				<div
					class="flex shrink-0 flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-muted/40 px-3.5 py-2.5"
				>
					<div class="min-w-0 space-y-0.5">
						<p class="text-xs font-medium text-foreground">
							{loading && !catalog ? 'Loading catalog…' : syncStatusText}
						</p>
						{#if catalog}
							<p class="text-[11px] text-muted-foreground tabular-nums">
								{catalog.synced_count.toLocaleString()} synced · {catalog.embedded_count.toLocaleString()}
								built-in
							</p>
						{/if}
					</div>
					{#if isAdmin}
						<div class="flex flex-wrap items-center gap-2">
							<Button
								variant="outline"
								size="sm"
								onclick={syncCatalog}
								disabled={syncing || loading}
							>
								<RiRefreshLine class={syncing ? 'animate-spin' : undefined} aria-hidden="true" />
								Sync catalog
							</Button>
							<Button size="sm" onclick={openAddForm} disabled={loading}>
								<RiAddLine aria-hidden="true" />
								Add custom rate
							</Button>
						</div>
					{/if}
				</div>

				<!-- Inline add / edit form -->
				{#if isAdmin && formOpen}
					<form
						class="shrink-0 space-y-3 rounded-lg border border-border bg-card p-4"
						novalidate
						onsubmit={submitRate}
					>
						<div class="flex items-center justify-between gap-2">
							<h3 class="text-sm font-semibold">
								{editingExisting ? 'Edit rate' : 'Add custom rate'}
							</h3>
							<Button
								type="button"
								variant="ghost"
								size="xs"
								onclick={() => (formOpen = false)}
								disabled={saving}
							>
								Cancel
							</Button>
						</div>

						<div class="grid gap-1.5">
							<Label for="p-model-id">Model ID</Label>
							<Input
								id="p-model-id"
								class="font-mono text-xs"
								maxlength={200}
								placeholder="e.g. claude-sonnet-4-20250514"
								disabled={editingExisting || saving}
								readonly={editingExisting}
								bind:value={modelId}
							/>
						</div>

						<div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
							<div class="grid gap-1.5">
								<Label for="p-in" class="text-xs">Input ($/1M)</Label>
								<Input
									id="p-in"
									type="number"
									inputmode="decimal"
									step="any"
									min="0"
									max="10000"
									class="font-mono text-xs tabular-nums"
									placeholder="0.00"
									disabled={saving}
									bind:value={inputPerM}
								/>
							</div>
							<div class="grid gap-1.5">
								<Label for="p-out" class="text-xs">Output ($/1M)</Label>
								<Input
									id="p-out"
									type="number"
									inputmode="decimal"
									step="any"
									min="0"
									max="10000"
									class="font-mono text-xs tabular-nums"
									placeholder="0.00"
									disabled={saving}
									bind:value={outputPerM}
								/>
							</div>
							<div class="grid gap-1.5">
								<Label for="p-cr" class="text-xs">Cache R ($/1M)</Label>
								<Input
									id="p-cr"
									type="number"
									inputmode="decimal"
									step="any"
									min="0"
									max="10000"
									class="font-mono text-xs tabular-nums"
									placeholder="Optional"
									disabled={saving}
									bind:value={cacheReadPerM}
								/>
							</div>
							<div class="grid gap-1.5">
								<Label for="p-cw" class="text-xs">Cache W ($/1M)</Label>
								<Input
									id="p-cw"
									type="number"
									inputmode="decimal"
									step="any"
									min="0"
									max="10000"
									class="font-mono text-xs tabular-nums"
									placeholder="Optional"
									disabled={saving}
									bind:value={cacheWritePerM}
								/>
							</div>
						</div>

						{#if formError}
							<p role="alert" class="text-xs text-destructive">{formError}</p>
						{/if}

						<div class="flex items-center justify-end gap-2 pt-1">
							<Button
								type="button"
								variant="outline"
								size="sm"
								onclick={() => (formOpen = false)}
								disabled={saving}
							>
								Cancel
							</Button>
							<Button type="submit" size="sm" disabled={saving}>
								{saving ? 'Saving…' : 'Save rate'}
							</Button>
						</div>
					</form>
				{/if}

				<!-- Filter bar -->
				<div class="flex shrink-0 flex-col gap-2.5 sm:flex-row sm:items-center sm:justify-between">
					<SegmentedControl
						bind:value={() => segment, setSegment}
						options={segmentOptions}
						aria-label="Filter models by status"
					/>
					<SearchInput
						bind:value={() => query, setQuery}
						class="sm:w-52"
						placeholder="Filter models…"
						aria-label="Filter models"
					/>
				</div>

				<!-- Model list -->
				{#if loading && !catalog}
					<div
						class="flex h-40 shrink-0 items-center justify-center rounded-lg border border-dashed border-border text-xs text-muted-foreground"
					>
						Loading model rates…
					</div>
				{:else if filtered.length === 0}
					<div
						class="flex h-36 shrink-0 items-center justify-center rounded-lg border border-dashed border-border px-4 text-center text-xs text-muted-foreground"
					>
						{items.length === 0
							? 'No models in the pricing catalog yet.'
							: 'No models match this filter.'}
					</div>
				{:else}
					<div
						bind:this={listEl}
						class="min-h-64 flex-1 overflow-y-auto rounded-lg border border-border bg-card"
					>
						<div class="relative w-full" style:height="{$virtualizer.getTotalSize()}px">
							{#each visibleRows as row (row.key)}
								{@const item = filtered[row.index]}
								<div
									data-index={row.index}
									class={[
										'absolute top-0 left-0 w-full space-y-2 px-3.5 py-3',
										row.index < filtered.length - 1 && 'border-b border-border'
									]}
									style:transform="translateY({row.start}px)"
									{@attach (el) => untrack(() => $virtualizer).measureElement(el)}
								>
									<div class="flex flex-wrap items-center justify-between gap-2">
										<div class="flex min-w-0 flex-wrap items-center gap-2">
											<span
												class="truncate font-mono text-xs font-medium text-foreground"
												title={item.model_id}
											>
												{item.model_id}
											</span>
											{#if item.in_use && segment !== 'in_use'}
												<Badge variant="outline" class="h-4 px-1.5 text-[10px] font-normal">
													In use
												</Badge>
											{/if}
											{#if item.source === 'custom'}
												<Badge variant="default">Custom</Badge>
											{:else if item.source === 'synced'}
												<Badge variant="secondary">Synced</Badge>
											{:else if item.source === 'embedded'}
												<Badge variant="outline">Built-in</Badge>
											{:else}
												<StatusPill tone="warning">Unpriced</StatusPill>
											{/if}
										</div>

										{#if isAdmin}
											<div class="flex shrink-0 items-center gap-1">
												<Button
													variant="ghost"
													size="xs"
													onclick={() => openEditForm(item)}
													aria-label={`Edit rate for ${item.model_id}`}
												>
													<RiEditLine aria-hidden="true" />
													Edit
												</Button>
												{#if item.source === 'custom'}
													<Button
														variant="ghost"
														size="xs"
														class="text-muted-foreground hover:bg-destructive/10 hover:text-destructive dark:hover:bg-destructive/15"
														onclick={() => confirmReset(item)}
														aria-label={`Reset custom rate for ${item.model_id}`}
													>
														<RiRestartLine aria-hidden="true" />
														Reset
													</Button>
												{/if}
											</div>
										{/if}
									</div>

									<div class="grid grid-cols-2 gap-x-4 gap-y-1 text-xs sm:grid-cols-4">
										<div class="flex items-baseline justify-between gap-2 sm:block">
											<span class="text-[11px] text-muted-foreground">In</span>
											<div class="font-mono text-foreground tabular-nums">
												{formatRate(item.effective?.input_per_m)}
											</div>
										</div>
										<div class="flex items-baseline justify-between gap-2 sm:block">
											<span class="text-[11px] text-muted-foreground">Out</span>
											<div class="font-mono text-foreground tabular-nums">
												{formatRate(item.effective?.output_per_m)}
											</div>
										</div>
										<div class="flex items-baseline justify-between gap-2 sm:block">
											<span class="text-[11px] text-muted-foreground">Cache R</span>
											<div class="font-mono text-muted-foreground tabular-nums">
												{formatRate(item.effective?.cache_read_per_m)}
											</div>
										</div>
										<div class="flex items-baseline justify-between gap-2 sm:block">
											<span class="text-[11px] text-muted-foreground">Cache W</span>
											<div class="font-mono text-muted-foreground tabular-nums">
												{formatRate(item.effective?.cache_write_per_m)}
											</div>
										</div>
									</div>
								</div>
							{/each}
						</div>
					</div>
				{/if}
			{/if}
		</div>
	</Sheet.Content>
</Sheet.Root>

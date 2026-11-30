<script lang="ts">
	import { api } from '#lib/api.js';
	import type { Busy } from '#lib/busy.svelte.js';
	import CopyCode from '#lib/components/copy-code.svelte';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiPencilLine from 'remixicon-svelte/icons/pencil-line';
	import {
		confirmDeleteMemory,
		deleteButtonClass,
		kindLabel,
		memoryKinds,
		type Memory,
		type MemoryKind
	} from './knowledge.js';
	import MemoryItem from './memory-item.svelte';

	// The Memory tab: this scope's active memories.
	let {
		memories,
		scopeLabel,
		busy,
		onedit
	}: {
		memories: Memory[];
		scopeLabel: string;
		busy: Busy;
		/** Open the memory dialog (null adds a memory). */
		onedit: (m: Memory | null) => void;
	} = $props();

	const ALL = 'all';

	let memoryQuery = $state('');
	let kindFilter = $state<MemoryKind | typeof ALL>(ALL);

	const memoryQ = $derived(memoryQuery.trim().toLowerCase());
	const shownMemories = $derived(
		memories.filter(
			(m) =>
				(kindFilter === ALL || m.kind === kindFilter) && m.content.toLowerCase().includes(memoryQ)
		)
	);
	const kindOptions = $derived([
		{ value: ALL, label: 'All', count: memories.length },
		...memoryKinds.map((k) => ({
			value: k,
			label: kindLabel[k],
			count: memories.filter((m) => m.kind === k).length
		}))
	]);

	function resetMemoryFilters() {
		memoryQuery = '';
		kindFilter = ALL;
	}
</script>

{#if memories.length === 0}
	<Empty.Root>
		<Empty.Header>
			<Empty.Title>No memories for {scopeLabel} yet</Empty.Title>
			<Empty.Description>
				Add one here, or comment <CopyCode code="@adudu remember: …" /> on any pull request.
			</Empty.Description>
		</Empty.Header>
		<Empty.Content>
			<Button onclick={() => onedit(null)}><RiAddLine /> Add memory</Button>
		</Empty.Content>
	</Empty.Root>
{:else}
	<Section.Root>
		<Section.Title class="sr-only">Memories for {scopeLabel}</Section.Title>
		<Section.Toolbar class="flex flex-col gap-2.5 lg:flex-row lg:items-center lg:justify-between">
			<div class="flex flex-col gap-2.5 sm:flex-row sm:items-center">
				<SearchInput
					bind:value={memoryQuery}
					class="sm:w-56"
					placeholder="Search memories…"
					aria-label="Search memories"
				/>
				<SegmentedControl
					bind:value={kindFilter}
					options={kindOptions}
					class="max-w-full overflow-x-auto"
					aria-label="Filter by kind"
				/>
			</div>
			<div class="flex items-center justify-between gap-3">
				<span class="text-xs whitespace-nowrap text-muted-foreground" aria-live="polite">
					Showing {shownMemories.length} of {memories.length}
				</span>
				<Button size="sm" onclick={() => onedit(null)}>
					<RiAddLine /> Add memory
				</Button>
			</div>
		</Section.Toolbar>
		<Section.Content flush>
			<div class="divide-y divide-border/70">
				{#each shownMemories as m (m.id)}
					<MemoryItem memory={m}>
						{#snippet actions()}
							<Switch
								aria-label="Enabled"
								disabled={busy.has(m.id)}
								bind:checked={
									() => m.enabled,
									(v) => busy.run(m.id, () => api('PATCH', `/memories/${m.id}`, { enabled: v }))
								}
							/>
							<span class="mr-auto text-xs text-muted-foreground sm:hidden">
								{m.enabled ? 'Enabled' : 'Disabled'}
							</span>
							<Button
								variant="ghost"
								size="icon-sm"
								class="text-muted-foreground"
								aria-label="Edit memory"
								title="Edit memory"
								disabled={busy.has(m.id)}
								onclick={() => onedit(m)}
							>
								<RiPencilLine />
							</Button>
							<Button
								variant="ghost"
								size="icon-sm"
								class={deleteButtonClass}
								aria-label="Delete memory"
								title="Delete memory"
								disabled={busy.has(m.id)}
								onclick={() => confirmDeleteMemory(m, busy)}
							>
								<RiDeleteBinLine />
							</Button>
						{/snippet}
					</MemoryItem>
				{:else}
					<p class="px-6 py-8 text-center text-xs text-muted-foreground">
						No memories match the current filter.
						<button
							type="button"
							class="ml-1 font-medium text-primary underline-offset-4 hover:underline"
							onclick={resetMemoryFilters}
						>
							Reset filters
						</button>
					</p>
				{/each}
			</div>
		</Section.Content>
	</Section.Root>
{/if}

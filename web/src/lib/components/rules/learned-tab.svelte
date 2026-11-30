<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api } from '#lib/api.js';
	import type { Busy } from '#lib/busy.svelte.js';
	import { confirm } from '#lib/confirm.svelte.js';
	import * as Section from '#lib/components/section/index.js';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiPencilLine from 'remixicon-svelte/icons/pencil-line';
	import { confirmDeleteMemory, deleteButtonClass, type Memory } from './knowledge.js';
	import MemoryItem from './memory-item.svelte';

	// The Pending and Rejected tabs: learned memories from every repository, narrowed by the scope.
	let {
		items,
		status,
		activeById,
		repoName,
		scopeLabel,
		isAdmin,
		busy,
		onedit
	}: {
		items: Memory[];
		status: 'pending' | 'rejected';
		/** Active memories by id, to show what a proposal replaces. */
		activeById: Record<string, Memory>;
		repoName: (id: string | null) => string | null;
		/** The repository scope's label, or null in the Global scope. */
		scopeLabel: string | null;
		isAdmin: boolean;
		busy: Busy;
		/** Open the memory dialog to edit, then approve, a proposal. */
		onedit: (m: Memory) => void;
	} = $props();

	function askReject(m: Memory) {
		confirm({
			title: 'Reject this memory?',
			text: 'It will not be used in reviews. Deleting it later from Rejected lets it be proposed again.',
			action: 'Reject',
			destructive: false,
			run: () =>
				busy.run(m.id, async () => {
					await api('POST', `/memories/${m.id}/reject`, {});
					toast.success('Memory rejected');
				})
		});
	}

	function approve(m: Memory) {
		busy.run(m.id, async () => {
			await api('POST', `/memories/${m.id}/approve`, {});
			toast.success('Approved and added to active memory');
		});
	}
</script>

{#if items.length === 0}
	<Empty.Root>
		<Empty.Description>
			{#if status === 'pending'}
				No learned memories are waiting for approval
				{scopeLabel ? `in ${scopeLabel}` : 'in any repository'}. Closed pull requests propose them
				when a repository learns with approval.
			{:else}
				No rejected memories{scopeLabel ? ` in ${scopeLabel}` : ''}.
			{/if}
		</Empty.Description>
	</Empty.Root>
{:else}
	<Section.Root>
		<Section.Header>
			<Section.Title>
				{status === 'pending' ? 'Proposals awaiting approval' : 'Rejected proposals'}
				<span class="font-normal text-muted-foreground">({items.length})</span>
			</Section.Title>
			<Section.Description>
				{#if status === 'pending'}
					Proposed automatically from closed pull requests{scopeLabel
						? ` in ${scopeLabel}`
						: ' across all repositories'}.
				{:else}
					Not used in reviews. Delete one to let it be proposed again.
				{/if}
			</Section.Description>
		</Section.Header>
		<Section.Content flush>
			<div class="divide-y divide-border/70">
				{#each items as m (m.id)}
					{#if status === 'pending'}
						<MemoryItem
							memory={m}
							repo={repoName(m.repository_id)}
							replaces={m.supersedes ? (activeById[m.supersedes]?.content ?? null) : null}
							actions={isAdmin ? pendingActions : undefined}
						>
							{#snippet badges()}
								<StatusPill tone="warning">Needs approval</StatusPill>
							{/snippet}
						</MemoryItem>
					{:else}
						<MemoryItem memory={m} repo={repoName(m.repository_id)}>
							{#snippet actions()}
								<Button
									variant="ghost"
									size="icon-sm"
									class={deleteButtonClass}
									aria-label="Delete rejected memory"
									title="Delete permanently"
									disabled={busy.has(m.id)}
									onclick={() => confirmDeleteMemory(m, busy)}
								>
									<RiDeleteBinLine />
								</Button>
							{/snippet}
						</MemoryItem>
					{/if}
				{/each}
			</div>
		</Section.Content>
	</Section.Root>
{/if}

{#snippet pendingActions(m: Memory)}
	<Button
		variant="outline"
		size="sm"
		class="hover:border-destructive/30 hover:bg-destructive/10 hover:text-destructive"
		disabled={busy.has(m.id)}
		onclick={() => askReject(m)}
	>
		Reject
	</Button>
	<Button variant="ghost" size="sm" disabled={busy.has(m.id)} onclick={() => onedit(m)}>
		<RiPencilLine /> Edit
	</Button>
	<Button size="sm" disabled={busy.has(m.id)} onclick={() => approve(m)}>
		<RiCheckLine /> Approve
	</Button>
{/snippet}

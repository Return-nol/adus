<script lang="ts">
	import { reload } from '#lib/api.js';
	import { Busy } from '#lib/busy.svelte.js';
	import { setParams } from '#lib/params.js';
	import { session } from '#lib/session.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import RepoName from '#lib/components/repo-name.svelte';
	import {
		confirmDeleteMemory,
		confirmDeleteRule,
		type Memory,
		type Rule
	} from '#lib/components/rules/knowledge.js';
	import LearnedTab from '#lib/components/rules/learned-tab.svelte';
	import MemorySheet from '#lib/components/rules/memory-sheet.svelte';
	import MemoryTab from '#lib/components/rules/memory-tab.svelte';
	import RuleSheet from '#lib/components/rules/rule-sheet.svelte';
	import RulesTab from '#lib/components/rules/rules-tab.svelte';
	import * as Select from '#lib/components/ui/select/index.js';
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import RiFolderLine from 'remixicon-svelte/icons/folder-line';
	import RiGlobalLine from 'remixicon-svelte/icons/global-line';
	import type { PageProps } from './$types';

	type Tab = 'rules' | 'memory' | 'pending' | 'rejected';

	const GLOBAL = 'global';

	let { data }: PageProps = $props();

	let tab = $state<Tab>('rules');
	const busy = new Busy();

	let ruleOpen = $state(false);
	let editRule = $state.raw<Rule | null>(null);
	let memoryOpen = $state(false);
	let editMemory = $state.raw<Memory | null>(null);
	let approveMemory = $state(false);

	// The server enforces admin too; this only hides pending/rejected controls for role `user`.
	const isAdmin = $derived(session.user?.role === 'admin');
	const repositoryId = $derived(data.repositoryId);
	const scopeRepo = $derived(data.repos.find((r) => r.id === repositoryId)?.display_name ?? null);
	const scopeLabel = $derived(scopeRepo ?? 'Global');
	const ScopeIcon = $derived(repositoryId ? RiFolderLine : RiGlobalLine);

	const inScope = (m: Memory) => !repositoryId || m.repository_id === repositoryId;
	const scopedPending = $derived(data.pending.filter(inScope));
	const scopedRejected = $derived(data.rejected.filter(inScope));

	function repoName(id: string | null): string | null {
		return id ? (data.repos.find((r) => r.id === id)?.display_name ?? 'Unknown repository') : null;
	}

	const setScope = (id: string) => setParams({ scope: id === GLOBAL ? null : id });

	function openRule(r: Rule | null) {
		editRule = r;
		ruleOpen = true;
	}

	function openMemory(m: Memory | null, approving: boolean) {
		editMemory = m;
		approveMemory = approving;
		memoryOpen = true;
	}
</script>

<Page.Root>
	<Page.Header>
		<Page.Title>Review rules</Page.Title>
		<Page.Description>
			Define custom review instructions and manage learned repository memories.
		</Page.Description>
		<Page.Actions class="flex-col items-stretch gap-1.5 sm:w-64">
			<span
				id="scope-label"
				class="flex items-center gap-1.5 text-[11px] font-semibold tracking-[0.06em] text-muted-foreground uppercase"
			>
				<ScopeIcon class="size-3.5" />
				Scope
			</span>
			<Select.Root type="single" bind:value={() => repositoryId ?? GLOBAL, setScope}>
				<Select.Trigger class="w-full" aria-labelledby="scope-label">
					{#if scopeRepo}<RepoName name={scopeRepo} />{:else}Global (all repositories){/if}
				</Select.Trigger>
				<Select.Content>
					<Select.Item value={GLOBAL} label="Global (all repositories)">
						Global (all repositories)
					</Select.Item>
					{#if data.repos.length > 0}
						<Select.Group>
							<Select.GroupHeading>Repositories</Select.GroupHeading>
							{#each data.repos as r (r.id)}
								<Select.Item value={r.id} label={r.display_name}>
									<RepoName name={r.display_name} />
								</Select.Item>
							{/each}
						</Select.Group>
					{/if}
				</Select.Content>
			</Select.Root>
		</Page.Actions>
	</Page.Header>

	<Tabs.Root bind:value={tab} class="gap-0">
		<Page.TabList aria-label="Review rules sections">
			<Page.Tab value="rules" count={data.rules.length}>Rules</Page.Tab>
			<Page.Tab value="memory" count={data.memories.length}>Memory</Page.Tab>
			<Page.Tab value="pending" count={scopedPending.length} tone="warning">Pending</Page.Tab>
			{#if isAdmin}
				<Page.Tab value="rejected" count={scopedRejected.length}>Rejected</Page.Tab>
			{/if}
		</Page.TabList>

		<!-- Keyed by scope: a new scope starts the tabs' filters from scratch. -->
		{#key repositoryId}
			<Tabs.Content value="rules" class="grid grid-cols-1 gap-4">
				<RulesTab
					rules={data.rules}
					globalRules={data.globalRules}
					{repositoryId}
					{scopeLabel}
					{busy}
					onedit={openRule}
					onglobal={() => setScope(GLOBAL)}
				/>
			</Tabs.Content>
			<Tabs.Content value="memory">
				<MemoryTab
					memories={data.memories}
					{scopeLabel}
					{busy}
					onedit={(m) => openMemory(m, false)}
				/>
			</Tabs.Content>
		{/key}
		<Tabs.Content value="pending">
			<LearnedTab
				items={scopedPending}
				status="pending"
				activeById={data.activeById}
				{repoName}
				scopeLabel={scopeRepo}
				{isAdmin}
				{busy}
				onedit={(m) => openMemory(m, true)}
			/>
		</Tabs.Content>
		{#if isAdmin}
			<Tabs.Content value="rejected">
				<LearnedTab
					items={scopedRejected}
					status="rejected"
					activeById={data.activeById}
					{repoName}
					scopeLabel={scopeRepo}
					{isAdmin}
					{busy}
					onedit={(m) => openMemory(m, true)}
				/>
			</Tabs.Content>
		{/if}
	</Tabs.Root>
</Page.Root>

<RuleSheet
	bind:open={ruleOpen}
	rule={editRule}
	{repositoryId}
	{scopeLabel}
	onsaved={reload}
	ondelete={(r) => {
		ruleOpen = false;
		confirmDeleteRule(r, busy);
	}}
/>
<MemorySheet
	bind:open={memoryOpen}
	memory={editMemory}
	{repositoryId}
	{scopeLabel}
	approve={approveMemory}
	onsaved={reload}
	ondelete={(m) => {
		memoryOpen = false;
		confirmDeleteMemory(m, busy);
	}}
/>

<script lang="ts">
	import { onMount } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';
	import CopyCode from '#lib/components/copy-code.svelte';
	import * as Page from '#lib/components/page/index.js';
	import RepoName from '#lib/components/repo-name.svelte';
	import * as Rows from '#lib/components/rows/index.js';
	import RowsSkeleton from '#lib/components/rows-skeleton.svelte';
	import InheritedRules from '#lib/components/rules/inherited-rules.svelte';
	import {
		kindLabel,
		memoryKinds,
		ruleColumns,
		ruleHeaders,
		severities,
		severityLabel,
		severityTone,
		type Memory,
		type MemoryKind,
		type Rule,
		type Severity
	} from '#lib/components/rules/knowledge.js';
	import MemoryDialog from '#lib/components/rules/memory-dialog.svelte';
	import MemoryItem from '#lib/components/rules/memory-item.svelte';
	import RuleDialog from '#lib/components/rules/rule-dialog.svelte';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import { Button, buttonVariants } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import * as Tabs from '#lib/components/ui/tabs/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiFolderLine from 'remixicon-svelte/icons/folder-line';
	import RiGlobalLine from 'remixicon-svelte/icons/global-line';
	import RiPencilLine from 'remixicon-svelte/icons/pencil-line';

	type Repo = { id: string; display_name: string };
	type Tab = 'rules' | 'memory' | 'pending' | 'rejected';

	const GLOBAL = 'global';
	const ALL = 'all';
	const tabLabels = ['Rules', 'Memory', 'Pending', 'Rejected'];
	const iconButton = 'text-muted-foreground';
	const globClass = 'max-w-full truncate font-mono text-[11.5px]';
	const deleteButton =
		'text-muted-foreground hover:bg-destructive/10 hover:text-destructive dark:hover:bg-destructive/15';

	// API responses are only ever reassigned, never mutated: `$state.raw` skips the proxy.
	let repos = $state.raw<Repo[]>([]);
	let scope = $state(GLOBAL);
	let tab = $state<Tab>('rules');

	let rules = $state.raw<Rule[]>([]);
	let globalRules = $state.raw<Rule[]>([]);
	let memories = $state.raw<Memory[]>([]);
	let scopeLoaded = $state(false);
	let scopeError = $state(false);
	// True after the first scope load: the tab bar keeps its pills across scope changes.
	let ready = $state(false);

	// Learned memories awaiting a decision, from every repository; a repository scope narrows them.
	let pending = $state.raw<Memory[]>([]);
	let rejected = $state.raw<Memory[]>([]);
	let activeById = $state.raw<Record<string, Memory>>({});
	let learnedLoaded = $state(false);
	let learnedError = $state(false);

	let ruleQuery = $state('');
	let severityFilter = $state<Severity | typeof ALL>(ALL);
	let memoryQuery = $state('');
	let kindFilter = $state<MemoryKind | typeof ALL>(ALL);
	let inheritedOpen = $state(false);

	// Ids (rule, memory) with a request in flight; their controls are disabled.
	const busy = new SvelteSet<string>();

	let ruleOpen = $state(false);
	let editRule = $state.raw<Rule | null>(null);
	let memoryOpen = $state(false);
	let editMemory = $state.raw<Memory | null>(null);
	let approveMemory = $state(false);
	let confirmOpen = $state(false);
	let confirm = $state.raw<{
		title: string;
		text: string;
		action: string;
		destructive: boolean;
		run: () => Promise<void>;
	} | null>(null);

	// The server enforces admin too; this only hides pending/rejected controls for role `user`.
	const isAdmin = $derived(session.user?.role === 'admin');
	const repositoryId = $derived(scope === GLOBAL ? null : scope);
	const scopeRepo = $derived(repos.find((r) => r.id === scope)?.display_name ?? null);
	const scopeLabel = $derived(scopeRepo ?? 'Global');
	const ScopeIcon = $derived(repositoryId ? RiFolderLine : RiGlobalLine);

	const ruleQ = $derived(ruleQuery.trim().toLowerCase());
	const shownRules = $derived(
		rules.filter(
			(r) =>
				(severityFilter === ALL || r.severity === severityFilter) &&
				(r.title.toLowerCase().includes(ruleQ) ||
					r.body.toLowerCase().includes(ruleQ) ||
					!!r.path_glob?.toLowerCase().includes(ruleQ))
		)
	);
	const severityOptions = $derived([
		{ value: ALL, label: 'All', count: rules.length },
		...severities.map((s) => ({
			value: s,
			label: severityLabel[s],
			count: rules.filter((r) => r.severity === s).length
		}))
	]);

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

	const inScope = (m: Memory) => !repositoryId || m.repository_id === repositoryId;
	const scopedPending = $derived(pending.filter(inScope));
	const scopedRejected = $derived(rejected.filter(inScope));

	function fail(e: unknown) {
		toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
	}

	function repoName(id: string | null): string | null {
		return id ? (repos.find((r) => r.id === id)?.display_name ?? 'Unknown repository') : null;
	}

	// Only the newest request may write results, so a slow response for a previous scope is dropped.
	let scopeSeq = 0;
	async function loadScope() {
		const mine = ++scopeSeq;
		const id = repositoryId;
		const repoQuery = id ? `&repository_id=${id}` : '';
		try {
			const [r, m, g] = await Promise.all([
				api<Rule[]>('GET', id ? `/rules?repository_id=${id}` : '/rules'),
				api<Memory[]>('GET', `/memories?status=active${repoQuery}`),
				id ? api<Rule[]>('GET', '/rules') : Promise.resolve([] as Rule[])
			]);
			if (mine !== scopeSeq) return;
			rules = r;
			memories = m;
			globalRules = g;
			scopeError = false;
		} catch (e) {
			if (mine !== scopeSeq) return;
			scopeError = true;
			fail(e);
		}
		scopeLoaded = true;
		ready = true;
	}

	async function loadLearned() {
		try {
			const [p, r, activeAll] = await Promise.all([
				api<Memory[]>('GET', '/memories?all=true&status=pending'),
				api<Memory[]>('GET', '/memories?all=true&status=rejected'),
				api<Memory[]>('GET', '/memories?all=true&status=active').catch(() => [] as Memory[])
			]);
			pending = p;
			rejected = r;
			activeById = Object.fromEntries(activeAll.map((m) => [m.id, m]));
			learnedError = false;
		} catch (e) {
			learnedError = true;
			fail(e);
		}
		learnedLoaded = true;
	}

	function reloadAll() {
		return Promise.all([loadScope(), loadLearned()]);
	}

	/** A new scope starts from a clean slate: skeleton, cleared filters, collapsed inherited list. */
	function setScope(id: string) {
		if (id === scope) return;
		scope = id;
		ruleQuery = '';
		severityFilter = ALL;
		memoryQuery = '';
		kindFilter = ALL;
		inheritedOpen = false;
		scopeLoaded = false;
		rules = [];
		memories = [];
		globalRules = [];
		loadScope();
	}

	function retryScope() {
		scopeLoaded = false;
		loadScope();
	}

	onMount(() => {
		loadScope();
		loadLearned();
		api<Repo[]>('GET', '/repositories').then((r) => (repos = r), fail);
	});

	/** Runs `fn` with `id` marked busy, then reloads (which also snaps a failed switch back). */
	async function guarded(id: string, fn: () => Promise<unknown>) {
		if (busy.has(id)) return;
		busy.add(id);
		try {
			await fn();
		} catch (e) {
			fail(e);
		}
		await reloadAll();
		busy.delete(id);
	}

	function ask(next: NonNullable<typeof confirm>) {
		confirm = next;
		confirmOpen = true;
	}

	function askDeleteRule(r: Rule) {
		ask({
			title: `Delete “${r.title}”?`,
			text: 'Adus will no longer enforce this rule when it reviews pull requests. This cannot be undone.',
			action: 'Delete',
			destructive: true,
			run: () => guarded(r.id, () => api('DELETE', `/rules/${r.id}`))
		});
	}

	function askDeleteMemory(m: Memory) {
		ask({
			title: 'Delete this memory?',
			text:
				m.status === 'rejected'
					? 'Deleting a rejected memory lets it be proposed again. This cannot be undone.'
					: 'It will be removed from future review context. This cannot be undone.',
			action: 'Delete',
			destructive: true,
			run: () => guarded(m.id, () => api('DELETE', `/memories/${m.id}`))
		});
	}

	function askReject(m: Memory) {
		ask({
			title: 'Reject this memory?',
			text: 'It will not be used in reviews. Deleting it later from Rejected lets it be proposed again.',
			action: 'Reject',
			destructive: false,
			run: () =>
				guarded(m.id, async () => {
					await api('POST', `/memories/${m.id}/reject`, {});
					toast.success('Memory rejected');
				})
		});
	}

	function approve(m: Memory) {
		guarded(m.id, async () => {
			await api('POST', `/memories/${m.id}/approve`, {});
			toast.success('Approved and added to active memory');
		});
	}

	function openRule(r: Rule | null) {
		editRule = r;
		ruleOpen = true;
	}

	function openMemory(m: Memory | null, approving: boolean) {
		editMemory = m;
		approveMemory = approving;
		memoryOpen = true;
	}

	function resetRuleFilters() {
		ruleQuery = '';
		severityFilter = ALL;
	}

	function resetMemoryFilters() {
		memoryQuery = '';
		kindFilter = ALL;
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
			<Select.Root type="single" bind:value={() => scope, setScope}>
				<Select.Trigger class="w-full" aria-labelledby="scope-label">
					{#if scopeRepo}<RepoName name={scopeRepo} />{:else}Global (all repositories){/if}
				</Select.Trigger>
				<Select.Content>
					<Select.Item value={GLOBAL} label="Global (all repositories)">
						Global (all repositories)
					</Select.Item>
					{#if repos.length > 0}
						<Select.Group>
							<Select.GroupHeading>Repositories</Select.GroupHeading>
							{#each repos as r (r.id)}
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
		<Page.TabList
			loading={!ready}
			skeletons={isAdmin ? tabLabels : tabLabels.slice(0, 3)}
			aria-label="Review rules sections"
		>
			<Page.Tab value="rules" count={rules.length}>Rules</Page.Tab>
			<Page.Tab value="memory" count={memories.length}>Memory</Page.Tab>
			<Page.Tab value="pending" count={scopedPending.length} tone="warning">Pending</Page.Tab>
			{#if isAdmin}
				<Page.Tab value="rejected" count={scopedRejected.length}>Rejected</Page.Tab>
			{/if}
		</Page.TabList>

		<!-- Rules -->
		<Tabs.Content value="rules" class="grid grid-cols-1 gap-4">
			{#if repositoryId && scopeLoaded && !scopeError}
				<InheritedRules
					rules={globalRules}
					bind:expanded={inheritedOpen}
					onedit={() => setScope(GLOBAL)}
				/>
			{/if}

			{#if scopeError}
				{@render loadFailed('Could not load this scope.', retryScope)}
			{:else if scopeLoaded && rules.length === 0}
				<Empty.Root>
					<Empty.Header>
						<Empty.Title>No custom rules for {scopeLabel}</Empty.Title>
						<Empty.Description>
							{#if repositoryId}
								Inherited Global rules still run on every pull request in this repository. Add a
								rule here to enforce repository-specific conventions.
							{:else}
								Rules tell the reviewer what to look for in every repository.
							{/if}
						</Empty.Description>
					</Empty.Header>
					<Empty.Content>
						<Button onclick={() => openRule(null)}><RiAddLine /> Add rule</Button>
					</Empty.Content>
				</Empty.Root>
			{:else}
				<Section.Root>
					<Section.Title class="sr-only">Rules for {scopeLabel}</Section.Title>
					<Section.Toolbar
						class="flex flex-col gap-2.5 lg:flex-row lg:items-center lg:justify-between"
					>
						{#if scopeLoaded}
							<div class="flex flex-col gap-2.5 sm:flex-row sm:items-center">
								<SearchInput
									bind:value={ruleQuery}
									class="sm:w-56"
									placeholder="Filter rules…"
									aria-label="Filter rules"
								/>
								<SegmentedControl
									bind:value={severityFilter}
									options={severityOptions}
									aria-label="Filter by severity"
								/>
							</div>
							<div class="flex items-center justify-between gap-3">
								<span class="text-xs whitespace-nowrap text-muted-foreground" aria-live="polite">
									Showing {shownRules.length} of {rules.length}
								</span>
								<Button size="sm" onclick={() => openRule(null)}><RiAddLine /> Add rule</Button>
							</div>
						{:else}
							{@render toolbarSkeleton()}
						{/if}
					</Section.Toolbar>
					<Section.Content flush>
						{#if !scopeLoaded}
							<RowsSkeleton columns={ruleColumns} headers={ruleHeaders} />
						{:else}
							<Rows.Root columns={ruleColumns} aria-label="Rules">
								<Rows.Header>
									{#each ruleHeaders as h (h)}
										<Rows.Head class={h ? undefined : 'text-right'}>{h || 'Actions'}</Rows.Head>
									{/each}
								</Rows.Header>
								{#each shownRules as r (r.id)}
									<Rows.Row inactive={!r.enabled}>
										<Rows.Cell variant="primary">
											<div class="min-w-0 space-y-0.5">
												<div class="text-[13px] font-semibold text-foreground">{r.title}</div>
												<p
													class="line-clamp-2 text-xs text-muted-foreground @4xl:truncate"
													title={r.body}
												>
													{r.body}
												</p>
											</div>
										</Rows.Cell>
										<Rows.Cell label="Path glob">
											{#if r.path_glob}
												<code class={globClass} title={r.path_glob}>{r.path_glob}</code>
											{:else}
												<span class="text-xs text-muted-foreground italic">All files</span>
											{/if}
										</Rows.Cell>
										<Rows.Cell label="Severity">
											<StatusPill tone={severityTone[r.severity]}>
												{severityLabel[r.severity]}
											</StatusPill>
										</Rows.Cell>
										<Rows.Cell label="Enabled">
											<Switch
												aria-label={`Enabled: ${r.title}`}
												disabled={busy.has(r.id)}
												bind:checked={
													() => r.enabled,
													(v) => guarded(r.id, () => api('PATCH', `/rules/${r.id}`, { enabled: v }))
												}
											/>
										</Rows.Cell>
										<Rows.Cell variant="actions">
											<Button
												variant="ghost"
												size="icon-sm"
												class={iconButton}
												aria-label={`Edit ${r.title}`}
												title="Edit rule"
												disabled={busy.has(r.id)}
												onclick={() => openRule(r)}
											>
												<RiPencilLine />
											</Button>
											<Button
												variant="ghost"
												size="icon-sm"
												class={deleteButton}
												aria-label={`Delete ${r.title}`}
												title="Delete rule"
												disabled={busy.has(r.id)}
												onclick={() => askDeleteRule(r)}
											>
												<RiDeleteBinLine />
											</Button>
										</Rows.Cell>
									</Rows.Row>
								{:else}
									<Rows.Empty>
										No rules match the current filter.
										<button
											type="button"
											class="ml-1 font-medium text-primary underline-offset-4 hover:underline"
											onclick={resetRuleFilters}
										>
											Reset filters
										</button>
									</Rows.Empty>
								{/each}
							</Rows.Root>
						{/if}
					</Section.Content>
				</Section.Root>
			{/if}
		</Tabs.Content>

		<!-- Memory -->
		<Tabs.Content value="memory">
			{#if scopeError}
				{@render loadFailed('Could not load this scope.', retryScope)}
			{:else if scopeLoaded && memories.length === 0}
				<Empty.Root>
					<Empty.Header>
						<Empty.Title>No memories for {scopeLabel} yet</Empty.Title>
						<Empty.Description>
							Add one here, or comment <CopyCode code="@adudu remember: …" /> on any pull request.
						</Empty.Description>
					</Empty.Header>
					<Empty.Content>
						<Button onclick={() => openMemory(null, false)}><RiAddLine /> Add memory</Button>
					</Empty.Content>
				</Empty.Root>
			{:else}
				<Section.Root>
					<Section.Title class="sr-only">Memories for {scopeLabel}</Section.Title>
					<Section.Toolbar
						class="flex flex-col gap-2.5 lg:flex-row lg:items-center lg:justify-between"
					>
						{#if scopeLoaded}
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
								<Button size="sm" onclick={() => openMemory(null, false)}>
									<RiAddLine /> Add memory
								</Button>
							</div>
						{:else}
							{@render toolbarSkeleton()}
						{/if}
					</Section.Toolbar>
					<Section.Content flush>
						{#if !scopeLoaded}
							{@render itemsSkeleton()}
						{:else}
							<div class="divide-y divide-border/70">
								{#each shownMemories as m (m.id)}
									<MemoryItem memory={m}>
										{#snippet actions()}
											<Switch
												aria-label="Enabled"
												disabled={busy.has(m.id)}
												bind:checked={
													() => m.enabled,
													(v) =>
														guarded(m.id, () => api('PATCH', `/memories/${m.id}`, { enabled: v }))
												}
											/>
											<span class="mr-auto text-xs text-muted-foreground sm:hidden">
												{m.enabled ? 'Enabled' : 'Disabled'}
											</span>
											<Button
												variant="ghost"
												size="icon-sm"
												class={iconButton}
												aria-label="Edit memory"
												title="Edit memory"
												disabled={busy.has(m.id)}
												onclick={() => openMemory(m, false)}
											>
												<RiPencilLine />
											</Button>
											<Button
												variant="ghost"
												size="icon-sm"
												class={deleteButton}
												aria-label="Delete memory"
												title="Delete memory"
												disabled={busy.has(m.id)}
												onclick={() => askDeleteMemory(m)}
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
						{/if}
					</Section.Content>
				</Section.Root>
			{/if}
		</Tabs.Content>

		<!-- Pending -->
		<Tabs.Content value="pending">
			{#if learnedError}
				{@render loadFailed('Could not load learned memories.', loadLearned)}
			{:else if learnedLoaded && scopedPending.length === 0}
				<Empty.Root>
					<Empty.Description>
						No learned memories are waiting for approval
						{repositoryId ? `in ${scopeLabel}` : 'in any repository'}. Closed pull requests propose
						them when a repository learns with approval.
					</Empty.Description>
				</Empty.Root>
			{:else}
				<Section.Root>
					<Section.Header>
						<Section.Title>
							Proposals awaiting approval
							{#if learnedLoaded}
								<span class="font-normal text-muted-foreground">({scopedPending.length})</span>
							{/if}
						</Section.Title>
						<Section.Description>
							Proposed automatically from closed pull requests{repositoryId
								? ` in ${scopeLabel}`
								: ' across all repositories'}.
						</Section.Description>
					</Section.Header>
					<Section.Content flush>
						{#if !learnedLoaded}
							{@render itemsSkeleton()}
						{:else}
							<div class="divide-y divide-border/70">
								{#each scopedPending as m (m.id)}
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
								{/each}
							</div>
						{/if}
					</Section.Content>
				</Section.Root>
			{/if}
		</Tabs.Content>

		<!-- Rejected -->
		{#if isAdmin}
			<Tabs.Content value="rejected">
				{#if learnedError}
					{@render loadFailed('Could not load learned memories.', loadLearned)}
				{:else if learnedLoaded && scopedRejected.length === 0}
					<Empty.Root>
						<Empty.Description>
							No rejected memories{repositoryId ? ` in ${scopeLabel}` : ''}.
						</Empty.Description>
					</Empty.Root>
				{:else}
					<Section.Root>
						<Section.Header>
							<Section.Title>
								Rejected proposals
								{#if learnedLoaded}
									<span class="font-normal text-muted-foreground">({scopedRejected.length})</span>
								{/if}
							</Section.Title>
							<Section.Description>
								Not used in reviews. Delete one to let it be proposed again.
							</Section.Description>
						</Section.Header>
						<Section.Content flush>
							{#if !learnedLoaded}
								{@render itemsSkeleton()}
							{:else}
								<div class="divide-y divide-border/70">
									{#each scopedRejected as m (m.id)}
										<MemoryItem memory={m} repo={repoName(m.repository_id)}>
											{#snippet actions()}
												<Button
													variant="ghost"
													size="icon-sm"
													class={deleteButton}
													aria-label="Delete rejected memory"
													title="Delete permanently"
													disabled={busy.has(m.id)}
													onclick={() => askDeleteMemory(m)}
												>
													<RiDeleteBinLine />
												</Button>
											{/snippet}
										</MemoryItem>
									{/each}
								</div>
							{/if}
						</Section.Content>
					</Section.Root>
				{/if}
			</Tabs.Content>
		{/if}
	</Tabs.Root>
</Page.Root>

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
	<Button variant="ghost" size="sm" disabled={busy.has(m.id)} onclick={() => openMemory(m, true)}>
		<RiPencilLine /> Edit
	</Button>
	<Button size="sm" disabled={busy.has(m.id)} onclick={() => approve(m)}>
		<RiCheckLine /> Approve
	</Button>
{/snippet}

{#snippet loadFailed(text: string, retry: () => void)}
	<Empty.Root>
		<Empty.Header>
			<Empty.Title>{text}</Empty.Title>
			<Empty.Description>Check that the server is running, then try again.</Empty.Description>
		</Empty.Header>
		<Empty.Content>
			<Button variant="outline" size="sm" onclick={retry}>Retry</Button>
		</Empty.Content>
	</Empty.Root>
{/snippet}

{#snippet toolbarSkeleton()}
	<span class="sr-only" role="status">Loading…</span>
	<div class="flex flex-col gap-2.5 sm:flex-row sm:items-center">
		<Skeleton class="h-9 w-full rounded-sm sm:w-56" />
		<Skeleton class="h-8 w-64 rounded-lg" />
	</div>
	<Skeleton class="h-8 w-28 self-end rounded-lg lg:self-auto" />
{/snippet}

{#snippet itemsSkeleton()}
	<div class="divide-y divide-border/70" aria-hidden="true">
		{#each { length: 3 }}
			<div class="space-y-2 px-(--card-spacing) py-4">
				<div class="flex gap-2">
					<Skeleton class="h-5 w-20 rounded-full" />
					<Skeleton class="h-5 w-32" />
				</div>
				<Skeleton class="h-4 w-full max-w-xl" />
				<Skeleton class="h-4 w-2/3 max-w-md" />
			</div>
		{/each}
	</div>
{/snippet}

<RuleDialog bind:open={ruleOpen} rule={editRule} {repositoryId} {scopeLabel} onsaved={reloadAll} />
<MemoryDialog
	bind:open={memoryOpen}
	memory={editMemory}
	{repositoryId}
	{scopeLabel}
	approve={approveMemory}
	onsaved={reloadAll}
/>

<AlertDialog.Root bind:open={confirmOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>{confirm?.title}</AlertDialog.Title>
			<AlertDialog.Description>{confirm?.text}</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action
				class={confirm?.destructive ? buttonVariants({ variant: 'destructive' }) : undefined}
				onclick={() => {
					confirmOpen = false;
					confirm?.run();
				}}
			>
				{confirm?.action}
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>

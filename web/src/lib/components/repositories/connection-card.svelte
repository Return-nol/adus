<script lang="ts" module>
	export type ReviewMode = 'generalist' | 'specialists';
	export type LearningMode = 'off' | 'approval' | 'auto';

	export type Repo = {
		id: string;
		connection_id: string;
		display_name: string;
		enabled: boolean;
		auto_review: boolean;
		review_provider_id: string | null;
		review_mode: ReviewMode | null;
		learning_mode: LearningMode;
	};

	/** The two repository fields pickers and filters need. */
	export type RepoRef = Pick<Repo, 'id' | 'display_name'>;

	export type RepoPatch = {
		enabled?: boolean;
		auto_review?: boolean;
		review_provider_id?: string | null;
		review_mode?: ReviewMode | null;
		learning_mode?: LearningMode;
	};

	export const reviewModeLabels: Record<ReviewMode, string> = {
		generalist: 'Generalist',
		specialists: 'Specialists'
	};

	export const learningModeLabels: Record<LearningMode, string> = {
		off: 'Off',
		approval: 'Needs approval',
		auto: 'Automatic'
	};

	/** The column default (migration 0009); anything else counts as an override. */
	export const DEFAULT_LEARNING: LearningMode = 'approval';

	export const isOverridden = (r: Repo) =>
		r.review_provider_id !== null || r.review_mode !== null || r.learning_mode !== DEFAULT_LEARNING;

	/** Desktop grid: name, enabled, auto review, provider, review mode, learning, remove. */
	export const repoColumns = 'minmax(0,1fr) 4.5rem 6rem 10rem 10rem 9rem 3.5rem';
	export const repoHeaders = [
		'Repository',
		'Enabled',
		'Auto review',
		'Provider',
		'Review mode',
		'Learning',
		''
	];
</script>

<script lang="ts">
	import type { Connection } from '#lib/components/connection-dialog.svelte';
	import MetaChip from '#lib/components/meta-chip.svelte';
	import type { Provider } from '#lib/components/provider-dialog.svelte';
	import RepoName from '#lib/components/repo-name.svelte';
	import * as Rows from '#lib/components/rows/index.js';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { cn } from '#lib/utils.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiKey2Line from 'remixicon-svelte/icons/key-2-line';
	import RiMore2Line from 'remixicon-svelte/icons/more-2-line';
	import RiRefreshLine from 'remixicon-svelte/icons/refresh-line';

	let {
		connection: c,
		repos,
		providers,
		isAdmin,
		onAddRepos,
		onRotate,
		onResync,
		onDelete,
		onPatch,
		onRemove
	}: {
		connection: Connection;
		/** This connection's repositories. */
		repos: Repo[];
		providers: Provider[];
		isAdmin: boolean;
		onAddRepos: () => void;
		onRotate: () => void;
		onResync: () => void;
		onDelete: () => void;
		onPatch: (repo: Repo, patch: RepoPatch) => void;
		onRemove: (repo: Repo) => void;
	} = $props();

	const kindLabel = { azure_devops: 'Azure DevOps', github: 'GitHub' };
	const status = {
		ok: { tone: 'success', label: 'Connected' },
		unverified: { tone: 'warning', label: 'Unverified' },
		invalid: { tone: 'danger', label: 'Invalid token' }
	} as const;

	let query = $state('');
	let filter = $state<'all' | 'enabled' | 'overridden'>('all');

	const q = $derived(query.trim().toLowerCase());
	const enabledCount = $derived(repos.filter((r) => r.enabled).length);
	const overriddenCount = $derived(repos.filter(isOverridden).length);
	const shown = $derived(
		repos.filter(
			(r) =>
				r.display_name.toLowerCase().includes(q) &&
				(filter === 'all' || (filter === 'enabled' ? r.enabled : isOverridden(r)))
		)
	);

	function providerLabel(id: string | null): string {
		return (id && providers.find((p) => p.id === id)?.name) || 'Default (global)';
	}

	function reviewModeLabel(mode: ReviewMode | null): string {
		return mode ? reviewModeLabels[mode] : 'Default (global)';
	}

	const triggerClass = (overridden: boolean) =>
		cn('w-full', overridden && 'border-primary/40 bg-primary/5 dark:bg-primary/10');
</script>

{#snippet overrideDot(on: boolean)}
	{#if on}<span class="size-1.5 shrink-0 rounded-full bg-primary" aria-hidden="true"></span>{/if}
{/snippet}

<Section.Root>
	<Section.Header class="gap-y-1">
		<Section.Title class="text-lg">
			{c.name}
			<Badge variant="secondary">{kindLabel[c.kind]}</Badge>
			<StatusPill tone={status[c.status].tone}>{status[c.status].label}</StatusPill>
		</Section.Title>
		<Section.Description class="flex flex-wrap items-center gap-x-1.5 gap-y-1 text-[12.5px]">
			<span>{c.org_or_owner}</span>
			<span aria-hidden="true">·</span>
			<span>PAT owner {c.pat_owner ?? 'unknown'}</span>
			<span aria-hidden="true">·</span>
			<MetaChip label="Token" value={`••••${c.token_last4}`} class="h-5" />
			<span aria-hidden="true">·</span>
			<span>{repos.length} {repos.length === 1 ? 'repository' : 'repositories'}</span>
		</Section.Description>
		{#if isAdmin}
			<Section.Actions>
				<Button variant="outline" size="sm" onclick={onAddRepos}>
					<RiAddLine /> Add repositories
				</Button>
				<DropdownMenu.Root>
					<DropdownMenu.Trigger>
						{#snippet child({ props })}
							<Button
								{...props}
								variant="outline"
								size="icon-sm"
								aria-label={`More actions for ${c.name}`}
							>
								<RiMore2Line />
							</Button>
						{/snippet}
					</DropdownMenu.Trigger>
					<DropdownMenu.Content align="end" class="w-48">
						<DropdownMenu.Item onSelect={onRotate}><RiKey2Line /> Rotate PAT</DropdownMenu.Item>
						<DropdownMenu.Item onSelect={onResync}>
							<RiRefreshLine /> Resync webhooks
						</DropdownMenu.Item>
						<DropdownMenu.Separator />
						<DropdownMenu.Item variant="destructive" onSelect={onDelete}>
							<RiDeleteBinLine /> Delete connection
						</DropdownMenu.Item>
					</DropdownMenu.Content>
				</DropdownMenu.Root>
			</Section.Actions>
		{/if}
	</Section.Header>

	{#if repos.length > 0}
		<Section.Toolbar class="flex flex-col gap-2.5 sm:flex-row sm:items-center sm:justify-between">
			<SearchInput
				bind:value={query}
				class="sm:w-64"
				placeholder="Filter repositories…"
				aria-label={`Filter ${c.name} repositories`}
			/>
			<div class="flex flex-wrap items-center justify-between gap-2.5">
				<SegmentedControl
					bind:value={filter}
					aria-label="Show repositories"
					options={[
						{ value: 'all', label: 'All', count: repos.length },
						{ value: 'enabled', label: 'Enabled', count: enabledCount },
						{ value: 'overridden', label: 'Overridden', count: overriddenCount }
					]}
				/>
				<span class="text-[11.5px] whitespace-nowrap text-muted-foreground" aria-live="polite">
					Showing {shown.length} of {repos.length}
				</span>
			</div>
		</Section.Toolbar>
	{/if}

	<Section.Content flush>
		<Rows.Root columns={repoColumns} aria-label={`${c.name} repositories`}>
			<Rows.Header>
				{#each repoHeaders as h, i (i)}
					<Rows.Head class="whitespace-nowrap">
						{#if h}{h}{:else}<span class="sr-only">Actions</span>{/if}
					</Rows.Head>
				{/each}
			</Rows.Header>
			{#each shown as repo (repo.id)}
				{@const locked = !isAdmin || !repo.enabled}
				<Rows.Row inactive={!repo.enabled}>
					<Rows.Cell variant="primary">
						<RepoName name={repo.display_name} />
					</Rows.Cell>
					<Rows.Cell label="Enabled">
						<Switch
							aria-label={`Enabled: ${repo.display_name}`}
							disabled={!isAdmin}
							bind:checked={() => repo.enabled, (v) => onPatch(repo, { enabled: v })}
						/>
					</Rows.Cell>
					<Rows.Cell label="Auto review">
						<Switch
							aria-label={`Auto review: ${repo.display_name}`}
							disabled={locked}
							bind:checked={() => repo.auto_review, (v) => onPatch(repo, { auto_review: v })}
						/>
					</Rows.Cell>
					<Rows.Cell label="Provider" class="@4xl:pr-1">
						{#if isAdmin}
							<Select.Root
								type="single"
								disabled={locked}
								bind:value={
									() => repo.review_provider_id ?? '',
									(v) => onPatch(repo, { review_provider_id: v || null })
								}
							>
								<Select.Trigger
									size="sm"
									class={triggerClass(repo.review_provider_id !== null)}
									aria-label={`Provider: ${repo.display_name}`}
								>
									<span class="flex min-w-0 items-center gap-1.5">
										{@render overrideDot(repo.review_provider_id !== null)}
										<span class="truncate">{providerLabel(repo.review_provider_id)}</span>
									</span>
								</Select.Trigger>
								<Select.Content>
									<Select.Item value="" label="Default (global)">Default (global)</Select.Item>
									{#each providers as p (p.id)}
										<Select.Item value={p.id} label={p.name}>{p.name}</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
						{:else}
							<span class="text-sm text-muted-foreground">
								{providerLabel(repo.review_provider_id)}
							</span>
						{/if}
					</Rows.Cell>
					<Rows.Cell label="Review mode" class="@4xl:pr-1">
						{#if isAdmin}
							<Select.Root
								type="single"
								disabled={locked}
								bind:value={
									() => repo.review_mode ?? '',
									(v) => onPatch(repo, { review_mode: (v || null) as ReviewMode | null })
								}
							>
								<Select.Trigger
									size="sm"
									class={triggerClass(repo.review_mode !== null)}
									aria-label={`Review mode: ${repo.display_name}`}
								>
									<span class="flex min-w-0 items-center gap-1.5">
										{@render overrideDot(repo.review_mode !== null)}
										<span class="truncate">{reviewModeLabel(repo.review_mode)}</span>
									</span>
								</Select.Trigger>
								<Select.Content>
									<Select.Item value="" label="Default (global)">Default (global)</Select.Item>
									{#each Object.entries(reviewModeLabels) as [value, label] (value)}
										<Select.Item {value} {label}>{label}</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
						{:else}
							<span class="text-sm text-muted-foreground">{reviewModeLabel(repo.review_mode)}</span>
						{/if}
					</Rows.Cell>
					<Rows.Cell label="Learning" class="@4xl:pr-1">
						{#if isAdmin}
							<Select.Root
								type="single"
								disabled={locked}
								bind:value={
									() => repo.learning_mode,
									(v) => onPatch(repo, { learning_mode: v as LearningMode })
								}
							>
								<Select.Trigger
									size="sm"
									class={triggerClass(repo.learning_mode !== DEFAULT_LEARNING)}
									aria-label={`Learning: ${repo.display_name}`}
								>
									<span class="flex min-w-0 items-center gap-1.5">
										{@render overrideDot(repo.learning_mode !== DEFAULT_LEARNING)}
										<span class="truncate">{learningModeLabels[repo.learning_mode]}</span>
									</span>
								</Select.Trigger>
								<Select.Content>
									{#each Object.entries(learningModeLabels) as [value, label] (value)}
										<Select.Item {value} {label}>{label}</Select.Item>
									{/each}
								</Select.Content>
							</Select.Root>
						{:else}
							<span class="text-sm text-muted-foreground">
								{learningModeLabels[repo.learning_mode]}
							</span>
						{/if}
					</Rows.Cell>
					<Rows.Cell variant="actions">
						{#if isAdmin}
							<Button
								variant="ghost"
								size="icon-sm"
								class="text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
								aria-label={`Remove ${repo.display_name}`}
								title="Remove repository"
								onclick={() => onRemove(repo)}
							>
								<RiDeleteBinLine />
							</Button>
						{/if}
					</Rows.Cell>
				</Rows.Row>
			{:else}
				<Rows.Empty>
					{#if repos.length === 0}
						No repositories yet.{#if isAdmin}
							Use <span class="font-medium text-foreground">Add repositories</span> to pick some.{/if}
					{:else}
						No repositories match the current filter.
					{/if}
				</Rows.Empty>
			{/each}
		</Rows.Root>
	</Section.Content>
</Section.Root>

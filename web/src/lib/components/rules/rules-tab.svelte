<script lang="ts">
	import { api } from '#lib/api.js';
	import type { Busy } from '#lib/busy.svelte.js';
	import { confirm } from '#lib/confirm.svelte.js';
	import * as Rows from '#lib/components/rows/index.js';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiPencilLine from 'remixicon-svelte/icons/pencil-line';
	import InheritedRules from './inherited-rules.svelte';
	import {
		deleteButtonClass,
		ruleColumns,
		ruleHeaders,
		severities,
		severityLabel,
		severityTone,
		type Rule,
		type Severity
	} from './knowledge.js';

	// The Rules tab: this scope's rules, plus the inherited Global ones in a repository scope.
	let {
		rules,
		globalRules,
		repositoryId,
		scopeLabel,
		busy,
		onedit,
		onglobal
	}: {
		rules: Rule[];
		globalRules: Rule[];
		repositoryId: string | null;
		scopeLabel: string;
		busy: Busy;
		/** Open the rule dialog (null adds a rule). */
		onedit: (r: Rule | null) => void;
		/** Switch the page to the Global scope. */
		onglobal: () => void;
	} = $props();

	const ALL = 'all';
	const globClass = 'max-w-full truncate font-mono text-[11.5px]';

	let ruleQuery = $state('');
	let severityFilter = $state<Severity | typeof ALL>(ALL);
	let inheritedOpen = $state(false);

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

	function askDelete(r: Rule) {
		confirm({
			title: `Delete “${r.title}”?`,
			text: 'Adus will no longer enforce this rule when it reviews pull requests. This cannot be undone.',
			run: () => busy.run(r.id, () => api('DELETE', `/rules/${r.id}`))
		});
	}

	function resetRuleFilters() {
		ruleQuery = '';
		severityFilter = ALL;
	}
</script>

{#if repositoryId}
	<InheritedRules rules={globalRules} bind:expanded={inheritedOpen} onedit={onglobal} />
{/if}

{#if rules.length === 0}
	<Empty.Root>
		<Empty.Header>
			<Empty.Title>No custom rules for {scopeLabel}</Empty.Title>
			<Empty.Description>
				{#if repositoryId}
					Inherited Global rules still run on every pull request in this repository. Add a rule here
					to enforce repository-specific conventions.
				{:else}
					Rules tell the reviewer what to look for in every repository.
				{/if}
			</Empty.Description>
		</Empty.Header>
		<Empty.Content>
			<Button onclick={() => onedit(null)}><RiAddLine /> Add rule</Button>
		</Empty.Content>
	</Empty.Root>
{:else}
	<Section.Root>
		<Section.Title class="sr-only">Rules for {scopeLabel}</Section.Title>
		<Section.Toolbar class="flex flex-col gap-2.5 lg:flex-row lg:items-center lg:justify-between">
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
				<Button size="sm" onclick={() => onedit(null)}><RiAddLine /> Add rule</Button>
			</div>
		</Section.Toolbar>
		<Section.Content flush>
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
								<p class="line-clamp-2 text-xs text-muted-foreground @4xl:truncate" title={r.body}>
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
									(v) => busy.run(r.id, () => api('PATCH', `/rules/${r.id}`, { enabled: v }))
								}
							/>
						</Rows.Cell>
						<Rows.Cell variant="actions">
							<Button
								variant="ghost"
								size="icon-sm"
								class="text-muted-foreground"
								aria-label={`Edit ${r.title}`}
								title="Edit rule"
								disabled={busy.has(r.id)}
								onclick={() => onedit(r)}
							>
								<RiPencilLine />
							</Button>
							<Button
								variant="ghost"
								size="icon-sm"
								class={deleteButtonClass}
								aria-label={`Delete ${r.title}`}
								title="Delete rule"
								disabled={busy.has(r.id)}
								onclick={() => askDelete(r)}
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
		</Section.Content>
	</Section.Root>
{/if}

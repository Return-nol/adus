<script lang="ts">
	import RepoName from '#lib/components/repo-name.svelte';
	import * as Section from '#lib/components/section/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';
	import RiArrowDownSLine from 'remixicon-svelte/icons/arrow-down-s-line';
	import CheckIcon from './check-icon.svelte';
	import CheckRow from './check-row.svelte';
	import { splitName, type Check } from './check.js';

	let {
		title,
		description,
		checks,
		busy = false
	}: { title: string; description: string; checks: Check[]; busy?: boolean } = $props();

	let showWebhooks = $state(false);

	// One summary row stands in for every healthy webhook (there is one per repository);
	// a broken webhook keeps its own row with the fix.
	const webhooks = $derived(checks.filter((c) => splitName(c).label === 'Webhooks'));
	const healthyHooks = $derived(webhooks.filter((c) => c.status === 'ok'));
	const rows = $derived(
		checks.filter((c) => splitName(c).label !== 'Webhooks' || c.status !== 'ok')
	);
</script>

<Section.Root>
	<Section.Header>
		<Section.Title>{title}</Section.Title>
		<Section.Description class="text-[13px]">{description}</Section.Description>
	</Section.Header>
	<Section.Content
		flush
		class={cn('divide-y divide-border/80 transition-opacity', busy && 'opacity-70')}
	>
		<!-- Names are not unique (two connections can share one), and the list is replaced wholesale. -->
		{#each rows as check, i (i)}
			<CheckRow {check} {busy} />
		{/each}
		{#if healthyHooks.length > 0}
			<div>
				<div
					class="flex flex-col gap-2 px-(--card-spacing) py-3.5 sm:flex-row sm:items-center sm:justify-between"
				>
					<span class="text-[13.5px] font-medium text-foreground">Repository webhooks</span>
					<span class="flex flex-wrap items-center gap-2.5">
						{#if busy}
							<span class="text-xs text-muted-foreground">Checking…</span>
						{:else}
							<span class="text-[13px] font-medium">
								{healthyHooks.length} / {webhooks.length} active
							</span>
						{/if}
						<CheckIcon status="ok" {busy} />
						<Button
							variant="outline"
							size="xs"
							class="h-7 px-2.5"
							aria-expanded={showWebhooks}
							onclick={() => (showWebhooks = !showWebhooks)}
						>
							{showWebhooks ? 'Hide list' : `Show all ${healthyHooks.length}`}
							<RiArrowDownSLine class={cn('transition-transform', showWebhooks && 'rotate-180')} />
						</Button>
					</span>
				</div>
				{#if showWebhooks}
					<ul
						class="grid grid-cols-1 gap-2 border-t border-border/70 bg-muted/30 px-(--card-spacing) pt-3 pb-4 sm:grid-cols-2"
					>
						{#each healthyHooks as hook, i (i)}
							<li
								class="flex items-center justify-between gap-2 rounded-lg border border-border bg-background px-3 py-2"
							>
								<RepoName name={splitName(hook).detail ?? hook.name} class="text-xs" />
								<span
									class="inline-flex shrink-0 items-center gap-1 text-[11px] font-medium text-success"
								>
									<span class="size-1.5 rounded-full bg-success" aria-hidden="true"></span> Active
								</span>
							</li>
						{/each}
					</ul>
				{/if}
			</div>
		{/if}
	</Section.Content>
</Section.Root>

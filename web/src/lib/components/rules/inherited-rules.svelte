<script lang="ts">
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';
	import RiArrowDownSLine from 'remixicon-svelte/icons/arrow-down-s-line';
	import RiGlobalLine from 'remixicon-svelte/icons/global-line';
	import { severityLabel, severityTone, type Rule } from './knowledge.js';

	// Global rules also run on every repository; a repository scope lists them read-only here.
	let {
		rules,
		expanded = $bindable(false),
		onedit
	}: {
		rules: Rule[];
		expanded?: boolean;
		/** Switch the page to the Global scope, where these rules are edited. */
		onedit: () => void;
	} = $props();

	const active = $derived(rules.filter((r) => r.enabled).length);
	const listId = $props.id();
</script>

<section
	aria-label="Inherited Global rules"
	class="overflow-hidden rounded-xl border border-border bg-card [--card-spacing:--spacing(4)] sm:[--card-spacing:--spacing(6)]"
>
	<div class="flex flex-wrap items-center justify-between gap-2 px-(--card-spacing) py-3">
		<div class="flex min-w-0 items-center gap-2 text-xs">
			<span
				class="inline-flex size-5 shrink-0 items-center justify-center rounded-md bg-primary/12 text-primary"
				aria-hidden="true"
			>
				<RiGlobalLine class="size-3.5" />
			</span>
			<span class="font-medium text-foreground">
				+ {active} inherited Global {active === 1 ? 'rule' : 'rules'} active
			</span>
			<span class="hidden text-muted-foreground sm:inline">
				· Evaluated alongside repository rules
			</span>
		</div>
		<div class="flex items-center gap-1.5">
			<Button variant="ghost" size="sm" class="text-muted-foreground" onclick={onedit}>
				Edit in Global
			</Button>
			{#if rules.length > 0}
				<Button
					variant="outline"
					size="sm"
					aria-expanded={expanded}
					aria-controls={listId}
					onclick={() => (expanded = !expanded)}
				>
					{expanded ? 'Hide' : 'Show'}
					<RiArrowDownSLine class={cn('transition-transform', expanded && 'rotate-180')} />
				</Button>
			{/if}
		</div>
	</div>
	{#if expanded}
		<ul id={listId} class="divide-y divide-border/70 border-t border-border/80 bg-background/60">
			{#each rules as r (r.id)}
				<li
					class={cn(
						'flex flex-wrap items-center justify-between gap-2 px-(--card-spacing) py-2.5 text-xs',
						!r.enabled && 'opacity-60'
					)}
				>
					<div class="min-w-0 flex-1">
						<div class="flex items-center gap-2">
							<span class="truncate font-medium text-foreground">{r.title}</span>
							<Badge variant="secondary" class="shrink-0">Global</Badge>
							{#if !r.enabled}<span class="text-muted-foreground italic">(disabled)</span>{/if}
						</div>
						<p class="mt-0.5 truncate text-muted-foreground" title={r.body}>{r.body}</p>
					</div>
					<div class="flex shrink-0 items-center gap-2">
						{#if r.path_glob}
							<code class="font-mono text-[11px]">{r.path_glob}</code>
						{:else}
							<span class="text-muted-foreground">All files</span>
						{/if}
						<StatusPill tone={severityTone[r.severity]}>{severityLabel[r.severity]}</StatusPill>
					</div>
				</li>
			{/each}
		</ul>
	{/if}
</section>

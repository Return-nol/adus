<script lang="ts">
	import { cn } from '#lib/utils.js';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';

	// Live password requirements: each turns green with a check once met.
	let { checks }: { checks: { label: string; met: boolean }[] } = $props();
</script>

<ul class="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-xs" aria-label="Requirements">
	{#each checks as c (c.label)}
		<li
			class={cn(
				'inline-flex items-center gap-1.5 transition-colors',
				c.met ? 'text-success' : 'text-muted-foreground'
			)}
		>
			{#if c.met}
				<RiCheckLine class="size-3.5" aria-hidden="true" />
			{:else}
				<span class="mx-1 size-1.5 rounded-full bg-current" aria-hidden="true"></span>
			{/if}
			{c.label}
			<span class="sr-only">{c.met ? '(met)' : '(not met)'}</span>
		</li>
	{/each}
</ul>

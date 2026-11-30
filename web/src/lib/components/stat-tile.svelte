<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		label,
		value,
		size = 'sm',
		title,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> & {
		label: string;
		/** Already formatted (e.g. a compact count); `title` can carry the exact figure. */
		value: string;
		/** `sm` for tiles inside a sheet, `lg` for a page's summary row. */
		size?: 'sm' | 'lg';
	} = $props();
</script>

<!-- A bordered figure: muted label, mono value, and an optional hint line (`children`). -->
<div
	bind:this={ref}
	data-slot="stat-tile"
	class={cn(
		'min-w-0 rounded-lg border border-border bg-background',
		size === 'sm' ? 'p-3' : 'p-4',
		className
	)}
	{...restProps}
>
	<p class={cn('text-muted-foreground', size === 'sm' ? 'text-[11px]' : 'text-xs')}>{label}</p>
	<p
		class={cn(
			'mt-0.5 truncate font-mono font-semibold text-foreground tabular-nums',
			size === 'sm' ? 'text-sm' : 'text-xl tracking-tight'
		)}
		{title}
	>
		{value}
	</p>
	{#if children}
		<div class="mt-1 text-[11.5px] text-muted-foreground">{@render children()}</div>
	{/if}
</div>

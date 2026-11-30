<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> = $props();
</script>

<!-- A bordered bottom row: totals, pagination. -->
<div
	bind:this={ref}
	data-slot="section-footer"
	class={cn(
		'flex flex-wrap items-center justify-between gap-3 border-t border-border/80 px-(--card-spacing) py-3 text-xs text-muted-foreground',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</div>

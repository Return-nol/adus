<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		inactive = false,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> & {
		/** Dims the row (a disabled repository or key). */
		inactive?: boolean;
	} = $props();
</script>

<div
	bind:this={ref}
	data-slot="rows-row"
	role="row"
	class={cn(
		'grid grid-cols-2 gap-x-2.5 gap-y-3 rounded-lg border border-border bg-background p-3 transition-[opacity,background-color]',
		'@4xl:grid-cols-(--rows-cols) @4xl:items-center @4xl:gap-0 @4xl:rounded-none @4xl:border-0 @4xl:border-b @4xl:border-border/70 @4xl:bg-transparent @4xl:p-0 @4xl:last:border-b-0 @4xl:hover:bg-muted/35',
		inactive && 'opacity-60',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</div>

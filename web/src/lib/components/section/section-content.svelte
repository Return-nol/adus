<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		flush = false,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> & {
		/** No padding: for tables and lists that run edge to edge. */
		flush?: boolean;
	} = $props();
</script>

<div
	bind:this={ref}
	data-slot="section-content"
	class={cn('min-w-0', !flush && 'p-(--card-spacing)', className)}
	{...restProps}
>
	{@render children?.()}
</div>

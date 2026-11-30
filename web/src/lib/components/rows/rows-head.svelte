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

<div
	bind:this={ref}
	data-slot="rows-head"
	role="columnheader"
	class={cn('min-w-0 px-2.5 py-2.5 first:pl-(--card-spacing) last:pr-(--card-spacing)', className)}
	{...restProps}
>
	{@render children?.()}
</div>

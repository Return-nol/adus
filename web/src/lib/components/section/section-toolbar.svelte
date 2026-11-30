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

<!-- A bordered row between the header and the content (filters, tabs). -->
<div
	bind:this={ref}
	data-slot="section-toolbar"
	class={cn('border-b border-border/80 px-(--card-spacing) py-3', className)}
	{...restProps}
>
	{@render children?.()}
</div>

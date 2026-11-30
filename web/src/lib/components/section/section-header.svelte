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

<!-- Title, description and other lines stack on the left; `Section.Actions` sits top-right on
`sm+` and below them on phones. -->
<div
	bind:this={ref}
	data-slot="section-header"
	class={cn(
		'grid grid-cols-1 items-start gap-x-4 gap-y-0.5 border-b border-border/80 px-(--card-spacing) py-4 sm:has-data-[slot=section-actions]:grid-cols-[minmax(0,1fr)_auto]',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</div>

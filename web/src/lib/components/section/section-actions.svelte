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
	data-slot="section-actions"
	class={cn(
		'mt-2.5 flex flex-wrap items-center gap-2 sm:col-start-2 sm:row-span-3 sm:row-start-1 sm:mt-0 sm:justify-self-end',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</div>

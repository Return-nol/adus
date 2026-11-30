<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLHeadingElement>> = $props();
</script>

<h1
	bind:this={ref}
	data-slot="page-title"
	class={cn(
		'min-w-0 font-display text-3xl font-medium tracking-[0.01em] text-foreground',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</h1>

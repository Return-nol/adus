<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';
	import { getSectionContext } from './context.js';

	let {
		ref = $bindable(null),
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLHeadingElement>> = $props();

	const { titleId } = getSectionContext();
</script>

<!-- Badges may sit inline after the text. -->
<h2
	bind:this={ref}
	id={titleId}
	data-slot="section-title"
	class={cn(
		'flex min-w-0 flex-wrap items-center gap-2 text-base font-semibold tracking-tight text-foreground',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</h2>

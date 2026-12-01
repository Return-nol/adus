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

<!-- Centered page column, one width (`max-w-page`, 60rem) on every page so headers and cards line
up when switching pages; wide enough that `Rows.*` lists inside a card show as tables (`@4xl`).
Full-bleed bands inside (`Page.Header divider`, `Page.SectionNav`) extend past it to the layout
column's edges, where `overflow-x-clip` in +layout.svelte cuts them. -->
<div
	bind:this={ref}
	data-slot="page"
	class={cn('mx-auto w-full max-w-page 2xl:max-w-page-wide', className)}
	{...restProps}
>
	{@render children?.()}
</div>

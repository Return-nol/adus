<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';
	import { setSectionContext } from './context.js';

	let {
		ref = $bindable(null),
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> = $props();

	const uid = $props.id();
	const titleId = `${uid}-title`;
	setSectionContext({ titleId });
</script>

<!-- A titled page section. Give it an `id` for `Page.SectionNav` links; `Section.Title` labels it. -->
<Card.Root
	bind:ref
	data-slot="section"
	role="region"
	aria-labelledby={titleId}
	class={cn(
		'scroll-mt-anchor gap-0 py-0 [--card-spacing:--spacing(4)] sm:[--card-spacing:--spacing(6)]',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</Card.Root>

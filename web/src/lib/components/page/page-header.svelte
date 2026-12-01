<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		divider = false,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLElement>> & {
		/** A full-bleed rule under the header (use when no `Page.SectionNav` follows). */
		divider?: boolean;
	} = $props();
</script>

<!-- Title and description stack on the left; `Page.Actions` sits top-right on `sm+` and below
them on phones. -->
<header
	bind:this={ref}
	data-slot="page-header"
	class={cn(
		'relative mb-5 grid grid-cols-1 items-start gap-x-6 gap-y-1 sm:has-data-[slot=page-actions]:grid-cols-[minmax(0,1fr)_auto]',
		divider &&
			'mb-6 pb-10 before:absolute before:right-[-100vw] before:bottom-0 before:left-[-100vw] before:border-b before:border-border/80',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</header>

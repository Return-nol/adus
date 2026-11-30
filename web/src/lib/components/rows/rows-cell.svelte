<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		variant = 'field',
		label,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> & {
		/**
		 * Phone placement: `primary` top-left (the row's name), `actions` top-right on the same
		 * line, `field` in the two-column grid below with its `label` as a caption.
		 */
		variant?: 'primary' | 'field' | 'actions';
		/** Caption shown above a `field` on phones (the table header names it on wide containers). */
		label?: string;
	} = $props();
</script>

<div
	bind:this={ref}
	data-slot="rows-cell"
	data-variant={variant}
	role="cell"
	class={cn(
		'flex min-w-0 @4xl:px-2.5 @4xl:py-2.5 @4xl:first:pl-(--card-spacing) @4xl:last:pr-(--card-spacing)',
		variant === 'primary' && 'col-start-1 row-start-1 items-center',
		variant === 'actions' &&
			'col-start-2 row-start-1 items-center justify-end gap-1 @4xl:col-start-auto @4xl:row-start-auto',
		variant === 'field' && 'flex-col gap-1 @4xl:flex-row @4xl:items-center',
		className
	)}
	{...restProps}
>
	{#if variant === 'field' && label}
		<span
			class="text-[10px] font-semibold tracking-wider text-muted-foreground uppercase @4xl:hidden"
		>
			{label}
		</span>
	{/if}
	{@render children?.()}
</div>

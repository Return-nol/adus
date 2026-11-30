<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		columns,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> & {
		/** CSS grid template for the table layout, e.g. `minmax(0,1fr) 5rem 9rem 3.5rem`. */
		columns: string;
	} = $props();
</script>

<!-- A row list that is a table when its container is at least 56rem wide (`@4xl`) and a stack of
mini-cards below that, from one markup. A container query rather than a viewport one, so the layout
follows the card's own width wherever it sits. -->
<div class="@container min-w-0">
	<div
		bind:this={ref}
		data-slot="rows"
		role="table"
		style:--rows-cols={columns}
		class={cn('flex min-w-0 flex-col gap-2.5 p-3 @4xl:gap-0 @4xl:p-0', className)}
		{...restProps}
	>
		{@render children?.()}
	</div>
</div>

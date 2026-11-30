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

<!-- One full-width message instead of rows (nothing yet, or nothing matches the filter). -->
<div bind:this={ref} data-slot="rows-empty" role="row" {...restProps}>
	<div role="cell" class={cn('px-6 py-8 text-center text-xs text-muted-foreground', className)}>
		{@render children?.()}
	</div>
</div>

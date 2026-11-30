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

<!-- A muted line under the title; repeat it for meta lines (owner, counts…). -->
<div
	bind:this={ref}
	data-slot="section-description"
	class={cn('min-w-0 text-xs text-muted-foreground', className)}
	{...restProps}
>
	{@render children?.()}
</div>

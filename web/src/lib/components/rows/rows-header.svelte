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

<!-- Column headings; hidden on phones, where each cell carries its own label. -->
<div
	bind:this={ref}
	data-slot="rows-header"
	role="row"
	class={cn(
		'hidden border-b border-border/80 bg-muted/35 text-[11px] font-medium tracking-[0.06em] text-muted-foreground uppercase @4xl:grid @4xl:grid-cols-(--rows-cols)',
		className
	)}
	{...restProps}
>
	{@render children?.()}
</div>

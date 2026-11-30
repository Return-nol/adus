<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		label,
		value,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLSpanElement>> & {
		label: string;
		/** Shown in mono and truncated; pass `children` instead for a fallback like "uses primary". */
		value?: string | null;
	} = $props();

	// Resets the global inline-`code` chip from layout.css: the chip itself is the frame.
	const valueClass =
		'min-w-0 truncate rounded-none bg-transparent p-0 font-mono text-[length:inherit] text-foreground';
</script>

<span
	bind:this={ref}
	data-slot="meta-chip"
	class={cn(
		'inline-flex h-6 max-w-full min-w-0 items-center gap-1.5 rounded-md border border-border bg-background px-2 text-[11.5px]',
		className
	)}
	{...restProps}
>
	<span class="shrink-0 text-muted-foreground">{label}</span>
	{#if value}
		<code class={valueClass} title={value}>{value}</code>
	{:else}
		{@render children?.()}
	{/if}
</span>

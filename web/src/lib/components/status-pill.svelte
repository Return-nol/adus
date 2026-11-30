<script lang="ts" module>
	/**
	 * `success` healthy, `warning` degraded or unconfirmed, `danger` failing, `neutral` no state.
	 * The status hues are a DESIGN.md exception reserved for status pills and dots.
	 */
	export type StatusTone = 'success' | 'warning' | 'danger' | 'neutral';
</script>

<script lang="ts">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		tone = 'neutral',
		pulse = false,
		class: className,
		children,
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLSpanElement>> & {
		tone?: StatusTone;
		/** Pulses the dot for work in progress (a running review). */
		pulse?: boolean;
	} = $props();
</script>

<span
	bind:this={ref}
	data-slot="status-pill"
	data-tone={tone}
	class={cn(
		'inline-flex h-5 w-fit shrink-0 items-center gap-1.5 rounded-full px-2.5 text-[11px] font-medium whitespace-nowrap',
		tone === 'success' && 'bg-success/12 text-success dark:bg-success/15',
		tone === 'warning' && 'bg-warning/12 text-warning dark:bg-warning/15',
		tone === 'danger' && 'bg-destructive/10 text-destructive dark:bg-destructive/15',
		tone === 'neutral' && 'bg-muted text-muted-foreground',
		className
	)}
	{...restProps}
>
	<span
		class={cn(
			'size-1.5 shrink-0 rounded-full',
			pulse && 'animate-pulse',
			tone === 'success' && 'bg-success',
			tone === 'warning' && 'bg-warning',
			tone === 'danger' && 'bg-destructive',
			tone === 'neutral' && 'bg-muted-foreground'
		)}
		aria-hidden="true"
	></span>
	{@render children?.()}
</span>

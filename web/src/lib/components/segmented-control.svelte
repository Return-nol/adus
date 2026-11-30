<script lang="ts" module>
	import type { Component } from 'svelte';

	export type SegmentOption<T extends string> = {
		value: T;
		label: string;
		count?: number;
		icon?: Component<{ class?: string }>;
	};
</script>

<script lang="ts" generics="T extends string">
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		value = $bindable(),
		options,
		class: className,
		...restProps
	}: WithElementRef<Omit<HTMLAttributes<HTMLDivElement>, 'children'>> & {
		value: T;
		options: SegmentOption<T>[];
		/** Name the group, e.g. "Filter repositories". */
		'aria-label': string;
	} = $props();
</script>

<!-- A pill toggle for a few mutually exclusive views or filters. -->
<div
	bind:this={ref}
	data-slot="segmented-control"
	role="group"
	class={cn('inline-flex w-fit rounded-lg border border-border bg-muted p-0.5', className)}
	{...restProps}
>
	{#each options as option (option.value)}
		{@const active = option.value === value}
		<button
			type="button"
			aria-pressed={active}
			class={cn(
				'inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium whitespace-nowrap transition-colors',
				active
					? 'bg-background text-foreground shadow-xs'
					: 'text-muted-foreground hover:text-foreground'
			)}
			onclick={() => (value = option.value)}
		>
			{#if option.icon}<option.icon class="size-3.5" />{/if}
			{option.label}
			{#if option.count !== undefined}
				<span class="font-mono text-[10.5px] opacity-70">{option.count}</span>
			{/if}
		</button>
	{/each}
</div>

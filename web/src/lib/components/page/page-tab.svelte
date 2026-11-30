<script lang="ts">
	import { Tabs as TabsPrimitive } from 'bits-ui';
	import { cn } from '#lib/utils.js';
	import { pillBaseClass } from './pill.js';

	let {
		ref = $bindable(null),
		count,
		tone = 'neutral',
		class: className,
		children,
		...restProps
	}: TabsPrimitive.TriggerProps & {
		/** Shown in a small mono chip after the label. */
		count?: number;
		/** `warning` tints the count chip for items that need attention (pending approvals). */
		tone?: 'neutral' | 'warning';
	} = $props();
</script>

<TabsPrimitive.Trigger
	bind:ref
	data-slot="page-tab"
	class={cn(
		pillBaseClass,
		'group/tab text-muted-foreground hover:bg-muted/60 hover:text-foreground data-[state=active]:bg-muted data-[state=active]:text-foreground data-[state=active]:hover:bg-muted',
		className
	)}
	{...restProps}
>
	{@render children?.()}
	{#if count !== undefined}
		<span
			class={cn(
				'rounded-full px-1.5 font-mono text-[10.5px] leading-4',
				tone === 'warning' && count > 0
					? 'bg-warning/15 font-semibold text-warning'
					: 'bg-muted text-muted-foreground group-data-[state=active]/tab:bg-background group-data-[state=active]/tab:text-foreground'
			)}
		>
			{count}
		</span>
	{/if}
</TabsPrimitive.Trigger>

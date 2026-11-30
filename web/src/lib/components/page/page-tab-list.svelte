<script lang="ts">
	import { Tabs as TabsPrimitive } from 'bits-ui';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { cn } from '#lib/utils.js';
	import { navBandClass, navRowClass } from './pill.js';

	let {
		ref = $bindable(null),
		loading = false,
		skeletons = [],
		class: className,
		children,
		...restProps
	}: TabsPrimitive.ListProps & {
		/** Render skeleton pills instead of the tabs. */
		loading?: boolean;
		/** Tab labels, used only to size the skeleton pills. */
		skeletons?: readonly string[];
	} = $props();
</script>

<!-- The Settings pill bar, for tabs: same sticky band under the page header, but its pills
switch `Tabs.Content` panels (keyboard roving focus from bits-ui) instead of scrolling. -->
<div class={navBandClass}>
	{#if loading}
		<div class={navRowClass} aria-hidden="true">
			{#each skeletons as label (label)}
				<Skeleton
					class="h-7 shrink-0 rounded-full"
					style={`width: ${label.length * 0.5 + 2.75}rem`}
				/>
			{/each}
		</div>
	{:else}
		<TabsPrimitive.List
			bind:ref
			data-slot="page-tab-list"
			class={cn(navRowClass, className)}
			{...restProps}
		>
			{@render children?.()}
		</TabsPrimitive.List>
	{/if}
</div>

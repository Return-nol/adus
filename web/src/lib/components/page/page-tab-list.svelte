<script lang="ts">
	import { Tabs as TabsPrimitive } from 'bits-ui';
	import { cn } from '#lib/utils.js';
	import { navBandClass, navRowClass } from './pill.js';

	let {
		ref = $bindable(null),
		class: className,
		children,
		...restProps
	}: TabsPrimitive.ListProps = $props();
</script>

<!-- The Settings pill bar, for tabs: same sticky band under the page header, but its pills
switch `Tabs.Content` panels (keyboard roving focus from bits-ui) instead of scrolling. -->
<div class={navBandClass}>
	<TabsPrimitive.List
		bind:ref
		data-slot="page-tab-list"
		class={cn(navRowClass, className)}
		{...restProps}
	>
		{@render children?.()}
	</TabsPrimitive.List>
</div>

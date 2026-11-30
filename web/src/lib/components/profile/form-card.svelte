<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { HTMLFormAttributes } from 'svelte/elements';
	import { cn } from '#lib/utils.js';

	// A form in card chrome: fields on top, a muted footer bar for the hint and the submit button.
	let {
		footer,
		class: className,
		children,
		...restProps
	}: HTMLFormAttributes & { footer: Snippet } = $props();
</script>

<form
	novalidate
	class={cn('overflow-hidden rounded-xl bg-card ring-1 ring-border/80', className)}
	{...restProps}
>
	<div class="space-y-4 p-5">{@render children?.()}</div>
	<div
		class="flex items-center justify-between gap-3 border-t border-border/80 bg-muted/35 px-5 py-3"
	>
		{@render footer()}
	</div>
</form>

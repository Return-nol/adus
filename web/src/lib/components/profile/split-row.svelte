<script lang="ts">
	import type { Snippet } from 'svelte';

	// One settings row: title and explanation on the left (a third of the width on `md+`), the
	// form card on the right; stacked on phones. Rows are separated by a rule.
	let {
		title,
		description,
		children
	}: {
		title: string;
		/** Text (and optional chips) under the title. */
		description: Snippet;
		children: Snippet;
	} = $props();

	const headingId = $props.id();
</script>

<section
	aria-labelledby={headingId}
	class="grid grid-cols-1 gap-5 border-b border-border/80 py-7 first:pt-0 last:border-b-0 md:grid-cols-12 md:gap-8"
>
	<div class="space-y-2 md:col-span-4">
		<h2 id={headingId} class="text-[15px] font-semibold tracking-tight text-foreground">
			{title}
		</h2>
		<div class="text-[13px] leading-relaxed text-muted-foreground">{@render description()}</div>
	</div>
	<div class="min-w-0 md:col-span-8">{@render children()}</div>
</section>

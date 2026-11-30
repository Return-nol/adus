<script lang="ts">
	import type { Snippet } from 'svelte';
	import BrandMark from '#lib/components/brand-mark.svelte';
	import ThemeToggle from '#lib/components/theme-toggle.svelte';
	import { cn } from '#lib/utils.js';

	// Signed-out pages: dot-grid backdrop with a soft orange glow, the brand lockup and one card for the form.
	let {
		title,
		description,
		note,
		children
	}: {
		title: string;
		description?: string;
		/** Small print at the bottom of the card, under a hairline. */
		note?: Snippet;
		children: Snippet;
	} = $props();

	const gridClass =
		'bg-[radial-gradient(color-mix(in_oklch,var(--muted-foreground)_24%,transparent)_1px,transparent_1px)] bg-size-[22px_22px] mask-[radial-gradient(ellipse_68%_62%_at_50%_50%,#000_35%,transparent_100%)]';
	const glowClass =
		'size-[30rem] -translate-1/2 rounded-full bg-primary/10 blur-[110px] dark:bg-primary/13';
</script>

<div class="fixed top-4 right-4 z-20">
	<ThemeToggle compact />
</div>

<div
	class="relative isolate flex min-h-screen flex-col items-center justify-center overflow-hidden px-4 py-12 sm:px-6"
>
	<div class={cn('pointer-events-none absolute inset-0 -z-10', gridClass)} aria-hidden="true"></div>
	<div
		class={cn('pointer-events-none absolute top-1/2 left-1/2 -z-10', glowClass)}
		aria-hidden="true"
	></div>

	<div class="flex w-full max-w-[26rem] flex-col items-center">
		<div class="mb-7 flex flex-col items-center text-center">
			<BrandMark size="lg" class="mb-3.5 shadow-sm" />
			<span class="font-display text-lg font-medium tracking-tight">Adus</span>
			<span class="mt-0.5 font-mono text-[11.5px] text-muted-foreground">AI Code Reviewer</span>
		</div>

		<main
			class="w-full rounded-xl bg-background p-6 text-card-foreground ring-1 ring-border/80 sm:p-7"
		>
			<div class="mb-6">
				<h1 class="font-display text-2xl font-medium tracking-tight">{title}</h1>
				{#if description}
					<p class="mt-1 text-sm text-muted-foreground">{description}</p>
				{/if}
			</div>
			{@render children()}
			{#if note}
				<div class="mt-5 border-t border-border/80 pt-4 text-center text-xs text-muted-foreground">
					{@render note()}
				</div>
			{/if}
		</main>
	</div>
</div>

<script lang="ts" module>
	export type NavSection = { id: string; label: string };
</script>

<script lang="ts">
	import type { Attachment } from 'svelte/attachments';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { cn } from '#lib/utils.js';
	import {
		navBandClass,
		navRowClass,
		pillActiveClass,
		pillBaseClass,
		pillIdleClass
	} from './pill.js';

	let {
		sections,
		label,
		loading = false
	}: {
		/** Each `id` must be the DOM id of a section on the page (e.g. a `Section.Root` id). */
		sections: readonly NavSection[];
		label: string;
		/** Render skeleton pills instead of links. */
		loading?: boolean;
	} = $props();

	let active = $state('');
	const current = $derived(active || sections[0]?.id);

	// Scroll only the bar so `pill` is visible: scrollIntoView would also move (and interrupt)
	// the page scroll.
	function reveal(bar: HTMLElement, pill: HTMLElement | null) {
		if (!pill) return;
		const b = bar.getBoundingClientRect();
		const p = pill.getBoundingClientRect();
		if (p.left < b.left) bar.scrollBy({ left: p.left - b.left - 20, behavior: 'smooth' });
		else if (p.right > b.right) bar.scrollBy({ left: p.right - b.right + 20, behavior: 'smooth' });
	}

	// Highlight the pill of the section in the upper part of the viewport, and keep it in view
	// when the bar scrolls sideways on narrow screens. Re-attaches when `sections` or `loading`
	// change.
	const trackSections: Attachment<HTMLElement> = (bar) => {
		if (loading) return;
		const observer = new IntersectionObserver(
			(entries) => {
				for (const entry of entries) {
					if (!entry.isIntersecting) continue;
					active = entry.target.id;
					reveal(bar, bar.querySelector(`[data-section="${CSS.escape(active)}"]`));
				}
			},
			{ rootMargin: '-20% 0px -65% 0px', threshold: 0 }
		);
		for (const s of sections) {
			const el = document.getElementById(s.id);
			if (el) observer.observe(el);
		}
		return () => observer.disconnect();
	};
</script>

<div class={navBandClass}>
	<nav
		{@attach trackSections}
		aria-label={label}
		aria-busy={loading || undefined}
		class={navRowClass}
	>
		{#if loading}
			{#each sections as s (s.id)}
				<Skeleton
					class="h-7 shrink-0 rounded-full"
					style={`width: ${s.label.length * 0.5 + 1.5}rem`}
				/>
			{/each}
		{:else}
			{#each sections as s (s.id)}
				<a
					href={`#${s.id}`}
					data-section={s.id}
					aria-current={current === s.id ? 'true' : undefined}
					class={cn(
						'shrink-0 snap-start rounded-full px-3 py-1.5 text-xs font-medium whitespace-nowrap transition-colors',
						current === s.id
							? 'bg-muted text-foreground'
							: 'text-muted-foreground hover:bg-muted/60 hover:text-foreground'
					)}
				>
					{s.label}
				</a>
			{/each}
		{/if}
	</nav>
</div>

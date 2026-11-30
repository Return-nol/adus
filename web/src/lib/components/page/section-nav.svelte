<script lang="ts" module>
	export type NavSection = { id: string; label: string };
</script>

<script lang="ts">
	import type { Attachment } from 'svelte/attachments';
	import { navBandClass, navPillClass, navRowClass } from './pill.js';

	let {
		sections,
		label
	}: {
		/** Each `id` must be the DOM id of a section on the page (e.g. a `Section.Root` id). */
		sections: readonly NavSection[];
		label: string;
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
	// when the bar scrolls sideways on narrow screens. Re-attaches when `sections`
	// change.
	const trackSections: Attachment<HTMLElement> = (bar) => {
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
	<nav {@attach trackSections} aria-label={label} class={navRowClass}>
		{#each sections as s (s.id)}
			<a
				href={`#${s.id}`}
				data-section={s.id}
				aria-current={current === s.id ? 'true' : undefined}
				class={navPillClass(current === s.id)}
			>
				{s.label}
			</a>
		{/each}
	</nav>
</div>

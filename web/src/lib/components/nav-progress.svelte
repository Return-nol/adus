<script lang="ts">
	import { loading } from '#lib/loading.svelte.js';
	import { cubicOut } from 'svelte/easing';

	// On finish, run from wherever the creep got to up to full width, then fade out.
	// A navigation that ended before the bar appeared (still at scale 0) just goes.
	function finish(node: HTMLElement) {
		const from = new DOMMatrix(getComputedStyle(node).transform).a;
		node.style.animation = 'none';
		return {
			duration: from > 0 ? 400 : 0,
			css: (t: number) => {
				const done = 1 - t;
				return `transform: scaleX(${from + (1 - from) * cubicOut(Math.min(done * 2, 1))}); opacity: ${Math.min(t * 2, 1)}`;
			}
		};
	}
</script>

{#if loading.active}
	<div
		class="bar fixed inset-x-0 top-0 z-50 h-0.5 bg-primary"
		role="progressbar"
		aria-label="Loading page"
		out:finish
	></div>
{/if}

<style>
	/* Hidden for the first 150 ms so quick navigations don't flash it, then it creeps towards 90%
	   (fast at first, slowing down) until the navigation or reload finishes. */
	.bar {
		transform-origin: left;
		transform: scaleX(0);
		animation: grow 10s cubic-bezier(0.1, 0.8, 0.2, 1) 150ms forwards;
	}
	@keyframes grow {
		to {
			transform: scaleX(0.9);
		}
	}
</style>

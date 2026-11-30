<script lang="ts">
	import { navigating } from '$app/state';
</script>

{#if navigating.to}
	<div
		class="bar fixed inset-x-0 top-0 z-50 h-0.5 bg-primary"
		role="progressbar"
		aria-label="Loading page"
	></div>
{/if}

<style>
	/* Hidden for the first 150 ms so quick navigations don't flash it, then it creeps towards 90%
	   (fast at first, slowing down) and disappears when the navigation finishes. */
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

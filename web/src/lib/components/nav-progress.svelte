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
	/* Appear only after 150 ms, so quick navigations don't flash the bar. */
	.bar {
		opacity: 0;
		animation: show 0s 150ms forwards;
	}
	@keyframes show {
		to {
			opacity: 1;
		}
	}
</style>

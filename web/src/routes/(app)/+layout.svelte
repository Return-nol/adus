<script lang="ts">
	import { loading } from '#lib/loading.svelte.js';
	import ConfirmDialog from '#lib/components/confirm-dialog.svelte';
	import TopBar from '#lib/components/top-bar.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
</script>

<div class="flex min-h-screen flex-col overflow-x-clip">
	<TopBar />
	<!-- While data loads the current page stays, dimmed (after 150 ms, so quick loads don't flicker). -->
	<main
		class={[
			'mx-auto w-full max-w-6xl 2xl:max-w-7xl flex-1 px-5 py-6 transition-opacity sm:px-8 sm:py-8',
			loading.active && 'opacity-60 delay-150'
		]}
		aria-busy={loading.active}
	>
		{@render children()}
	</main>
</div>

<ConfirmDialog />

<script lang="ts">
	import ConfirmDialog from '#lib/components/confirm-dialog.svelte';
	import TopBar from '#lib/components/top-bar.svelte';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();
</script>

<div class="flex min-h-screen flex-col overflow-x-clip">
	<TopBar />
	<main class="mx-auto w-full max-w-6xl flex-1 px-5 py-6 sm:px-8 sm:py-8">
		{@render children()}
	</main>
</div>

<ConfirmDialog />

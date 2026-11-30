<script lang="ts">
	import { page } from '$app/state';
	import { HOME_PATH } from '#lib/session.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';

	// Reached by unknown URLs and by a failed session check (server unreachable).
	const notFound = $derived(page.status === 404);
</script>

<div class="flex min-h-screen items-center justify-center p-6">
	<div
		class="grid w-full max-w-sm gap-4 rounded-xl border border-border bg-card p-6 text-card-foreground"
	>
		<p class="text-sm">{notFound ? 'Page not found.' : page.error?.message}</p>
		{#if notFound}
			<Button class="w-fit" href={HOME_PATH}>Go home</Button>
		{:else}
			<Button class="w-fit" onclick={() => location.reload()}>Retry</Button>
		{/if}
	</div>
</div>

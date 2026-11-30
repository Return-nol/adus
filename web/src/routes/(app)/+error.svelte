<script lang="ts">
	import { refreshAll } from '$app/navigation';
	import { page } from '$app/state';
	import * as Page from '#lib/components/page/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
</script>

<Page.Root>
	<Empty.Root>
		<Empty.Header>
			<Empty.Title>{page.error?.message}</Empty.Title>
			{#if page.status !== 403}
				<Empty.Description>Check that the server is running, then try again.</Empty.Description>
			{/if}
		</Empty.Header>
		{#if page.status !== 403}
			<Empty.Content>
				<Button variant="outline" onclick={() => refreshAll()}>Retry</Button>
			</Empty.Content>
		{/if}
	</Empty.Root>
</Page.Root>

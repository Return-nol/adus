<script lang="ts">
	import { confirmState } from '#lib/confirm.svelte.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import { buttonVariants } from '#lib/components/ui/button/index.js';

	const options = $derived(confirmState.options);
</script>

<AlertDialog.Root bind:open={confirmState.open}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>{options?.title}</AlertDialog.Title>
			<AlertDialog.Description>{options?.text}</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action
				class={options?.destructive === false
					? undefined
					: buttonVariants({ variant: 'destructive' })}
				onclick={() => {
					confirmState.open = false;
					options?.run();
				}}
			>
				{options?.action ?? 'Delete'}
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>

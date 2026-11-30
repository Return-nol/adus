<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api, reload, toastError } from '#lib/api.js';
	import { Busy } from '#lib/busy.svelte.js';
	import { confirm } from '#lib/confirm.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import AddRepoDialog from '#lib/components/add-repo-dialog.svelte';
	import ConnectionDialog, {
		type Connection,
		type WebhookError
	} from '#lib/components/connection-dialog.svelte';
	import * as Page from '#lib/components/page/index.js';
	import ConnectionCard, {
		type Repo,
		type RepoPatch
	} from '#lib/components/repositories/connection-card.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	let connDialogOpen = $state(false);
	let addOpen = $state(false);
	let selected = $state.raw<Connection | null>(null);
	const busy = new Busy();

	// The server enforces admin too; this only disables controls for role `user`.
	const isAdmin = $derived(session.user?.role === 'admin');

	function warnWebhooks(errors: WebhookError[]) {
		if (errors.length === 0) return;
		const lines = errors.map((w) => {
			const repo = data.repos.find((r) => r.id === w.repository_id);
			return `${repo ? repo.display_name : w.repository_id}: ${w.message}`;
		});
		toast.warning('Some webhooks could not be synced', { description: lines.join('\n') });
	}

	async function afterSave(errors: WebhookError[]) {
		await reload();
		warnWebhooks(errors);
	}

	function resync(c: Connection) {
		busy.run(c.id, async () => {
			const r = await api<{ synced: number; webhook_errors: WebhookError[] }>(
				'POST',
				`/connections/${c.id}/resync-webhooks`
			);
			toast.success(`Webhooks synced for ${r.synced} repositor${r.synced === 1 ? 'y' : 'ies'}`);
			warnWebhooks(r.webhook_errors);
		});
	}

	// Not guarded by `busy`: the card has no busy state, and two quick edits to one row must both land.
	function patchRepo(repo: Repo, patch: RepoPatch) {
		api('PATCH', `/repositories/${repo.id}`, patch).catch(toastError).then(reload); // also snaps a failed switch back
	}

	// A 409 connection_in_use is toasted by `busy.run`.
	function askDelete(id: string, title: string, text: string, path: string) {
		confirm({ title, text, run: () => busy.run(id, () => api('DELETE', path)) });
	}

	function addConnection() {
		selected = null;
		connDialogOpen = true;
	}
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>Repositories</Page.Title>
		<Page.Description>
			Connect Git providers and configure per-repository review overrides.
		</Page.Description>
		{#if isAdmin}
			<Page.Actions>
				<Button onclick={addConnection}><RiAddLine /> Add connection</Button>
			</Page.Actions>
		{/if}
	</Page.Header>

	{#if data.connections.length === 0}
		<Empty.Root>
			<Empty.Header>
				<Empty.Title>No Git connections yet</Empty.Title>
				<Empty.Description>
					{isAdmin
						? 'Connect Azure DevOps or GitHub with a PAT to start reviewing pull requests.'
						: 'An admin needs to connect a Git provider.'}
				</Empty.Description>
			</Empty.Header>
			{#if isAdmin}
				<Empty.Content>
					<Button onclick={addConnection}><RiAddLine /> Add connection</Button>
				</Empty.Content>
			{/if}
		</Empty.Root>
	{:else}
		<div class="grid grid-cols-1 gap-6">
			{#each data.connections as c (c.id)}
				<ConnectionCard
					connection={c}
					repos={data.repos.filter((r) => r.connection_id === c.id)}
					providers={data.providers}
					{isAdmin}
					onAddRepos={() => {
						selected = c;
						addOpen = true;
					}}
					onRotate={() => {
						selected = c;
						connDialogOpen = true;
					}}
					onResync={() => resync(c)}
					onDelete={() =>
						askDelete(
							c.id,
							`Delete connection ${c.name}?`,
							'Remove its repositories first. This cannot be undone.',
							`/connections/${c.id}`
						)}
					onPatch={patchRepo}
					onRemove={(repo) =>
						askDelete(
							repo.id,
							`Remove ${repo.display_name}?`,
							'Its webhooks are deleted from the provider.',
							`/repositories/${repo.id}`
						)}
				/>
			{/each}
		</div>
	{/if}
</Page.Root>

<ConnectionDialog bind:open={connDialogOpen} connection={selected} onsaved={afterSave} />
<AddRepoDialog bind:open={addOpen} connection={selected} onadded={reload} />

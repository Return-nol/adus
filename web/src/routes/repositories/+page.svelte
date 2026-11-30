<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';
	import AddRepoDialog from '#lib/components/add-repo-dialog.svelte';
	import ConnectionDialog, {
		type Connection,
		type WebhookError
	} from '#lib/components/connection-dialog.svelte';
	import * as Page from '#lib/components/page/index.js';
	import type { Provider } from '#lib/components/provider-dialog.svelte';
	import ConnectionCard, {
		repoColumns,
		repoHeaders,
		type Repo,
		type RepoPatch
	} from '#lib/components/repositories/connection-card.svelte';
	import RowsSkeleton from '#lib/components/rows-skeleton.svelte';
	import * as Section from '#lib/components/section/index.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';

	// API responses are only ever reassigned, never mutated: `$state.raw` skips the proxy.
	let connections = $state.raw<Connection[]>([]);
	let repos = $state.raw<Repo[]>([]);
	let providers = $state.raw<Provider[]>([]);
	let loaded = $state(false);
	let connDialogOpen = $state(false);
	let addOpen = $state(false);
	let selected = $state.raw<Connection | null>(null);
	let confirmOpen = $state(false);
	let confirm = $state<{ title: string; text: string; run: () => Promise<void> } | null>(null);

	// The server enforces admin too; this only disables controls for role `user`.
	const isAdmin = $derived(session.user?.role === 'admin');

	function fail(e: unknown) {
		toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
	}

	async function load() {
		try {
			[connections, repos, providers] = await Promise.all([
				api<Connection[]>('GET', '/connections'),
				api<Repo[]>('GET', '/repositories'),
				api<Provider[]>('GET', '/ai-providers')
			]);
		} catch (e) {
			fail(e);
		}
		loaded = true;
	}

	onMount(load);

	function warnWebhooks(errors: WebhookError[]) {
		if (errors.length === 0) return;
		const lines = errors.map((w) => {
			const repo = repos.find((r) => r.id === w.repository_id);
			return `${repo ? repo.display_name : w.repository_id}: ${w.message}`;
		});
		toast.warning('Some webhooks could not be synced', { description: lines.join('\n') });
	}

	async function afterSave(errors: WebhookError[]) {
		await load();
		warnWebhooks(errors);
	}

	async function resync(c: Connection) {
		try {
			const r = await api<{ synced: number; webhook_errors: WebhookError[] }>(
				'POST',
				`/connections/${c.id}/resync-webhooks`
			);
			toast.success(`Webhooks synced for ${r.synced} repositor${r.synced === 1 ? 'y' : 'ies'}`);
			await load();
			warnWebhooks(r.webhook_errors);
		} catch (e) {
			fail(e);
		}
	}

	async function patchRepo(repo: Repo, patch: RepoPatch) {
		try {
			await api('PATCH', `/repositories/${repo.id}`, patch);
		} catch (e) {
			fail(e);
		}
		await load(); // also snaps a failed switch back
	}

	function askDelete(title: string, text: string, path: string) {
		confirm = {
			title,
			text,
			run: async () => {
				try {
					await api('DELETE', path);
					await load();
				} catch (e) {
					fail(e); // e.g. 409 connection_in_use
				}
			}
		};
		confirmOpen = true;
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
				<Button disabled={!loaded} onclick={addConnection}><RiAddLine /> Add connection</Button>
			</Page.Actions>
		{/if}
	</Page.Header>

	{#if !loaded}
		<div class="grid grid-cols-1 gap-6" aria-busy="true">
			<span class="sr-only" role="status">Loading…</span>
			{#each { length: 2 } as _, i (i)}
				<Section.Root aria-hidden="true">
					<Section.Header class="gap-y-2">
						<div class="flex flex-wrap items-center gap-2">
							<Skeleton class="h-6 w-32" />
							<Skeleton class="h-5 w-24 rounded-full" />
							<Skeleton class="h-5 w-20 rounded-full" />
						</div>
						<Skeleton class="h-4 w-full max-w-80" />
						{#if isAdmin}
							<Section.Actions>
								<Skeleton class="h-8 w-36 rounded-md" />
								<Skeleton class="size-8 rounded-md" />
							</Section.Actions>
						{/if}
					</Section.Header>
					<Section.Toolbar
						class="flex flex-col gap-2.5 sm:flex-row sm:items-center sm:justify-between"
					>
						<Skeleton class="h-9 w-full rounded-sm sm:w-64" />
						<Skeleton class="h-8 w-60 rounded-lg" />
					</Section.Toolbar>
					<Section.Content flush>
						<RowsSkeleton columns={repoColumns} headers={repoHeaders} rows={i === 0 ? 4 : 2} />
					</Section.Content>
				</Section.Root>
			{/each}
		</div>
	{:else if connections.length === 0}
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
			{#each connections as c (c.id)}
				<ConnectionCard
					connection={c}
					repos={repos.filter((r) => r.connection_id === c.id)}
					{providers}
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
							`Delete connection ${c.name}?`,
							'Remove its repositories first. This cannot be undone.',
							`/connections/${c.id}`
						)}
					onPatch={patchRepo}
					onRemove={(repo) =>
						askDelete(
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
<AddRepoDialog bind:open={addOpen} connection={selected} onadded={load} />

<AlertDialog.Root bind:open={confirmOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>{confirm?.title}</AlertDialog.Title>
			<AlertDialog.Description>{confirm?.text}</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action
				onclick={() => {
					confirmOpen = false;
					confirm?.run();
				}}
			>
				Delete
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>

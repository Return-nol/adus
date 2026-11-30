<script lang="ts">
	import { onMount } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';
	import AiKeyDialog from '#lib/components/ai-key-dialog.svelte';
	import ProviderCard, {
		keyColumns,
		keyHeaders
	} from '#lib/components/ai-providers/provider-card.svelte';
	import * as Page from '#lib/components/page/index.js';
	import ProviderDialog, {
		type AiKey,
		type Provider
	} from '#lib/components/provider-dialog.svelte';
	import RowsSkeleton from '#lib/components/rows-skeleton.svelte';
	import * as Section from '#lib/components/section/index.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';

	// Only the fields this page reads or must send back on `PUT /settings`.
	type Settings = {
		default_provider_id: string | null;
		max_files_per_review: number;
		max_patch_lines_per_file: number;
	};

	// API responses are only ever reassigned, never mutated: `$state.raw` skips the proxy.
	let providers = $state.raw<Provider[]>([]);
	let settings = $state.raw<Settings | null>(null);
	let loaded = $state(false);
	// Ids (provider, key) with a request in flight; their buttons are disabled.
	const busy = new SvelteSet<string>();
	// Key ids being tested, so only their Test button says "Testing…".
	const testing = new SvelteSet<string>();

	let providerOpen = $state(false);
	let editProvider = $state.raw<Provider | null>(null);
	let keyOpen = $state(false);
	let keyProviderId = $state('');
	let editKey = $state.raw<AiKey | null>(null);
	let confirmOpen = $state(false);
	let confirm = $state<{ title: string; text: string; run: () => Promise<void> } | null>(null);

	// The server enforces admin too; this only hides/disables controls for role `user`.
	const isAdmin = $derived(session.user?.role === 'admin');

	function fail(e: unknown) {
		toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
	}

	async function load() {
		try {
			[providers, settings] = await Promise.all([
				api<Provider[]>('GET', '/ai-providers'),
				api<Settings>('GET', '/settings')
			]);
		} catch (e) {
			fail(e);
		}
		loaded = true;
	}

	onMount(load);

	/** Runs `fn` with `id` marked busy, then reloads (which also snaps a failed switch back). */
	async function guarded(id: string, fn: () => Promise<unknown>) {
		if (busy.has(id)) return;
		busy.add(id);
		try {
			await fn();
		} catch (e) {
			fail(e); // e.g. 409 provider_in_use
		}
		await load();
		busy.delete(id);
	}

	function askDelete(id: string, title: string, text: string, path: string) {
		confirm = { title, text, run: () => guarded(id, () => api('DELETE', path)) };
		confirmOpen = true;
	}

	async function runTest(k: AiKey) {
		if (busy.has(k.id)) return;
		busy.add(k.id);
		testing.add(k.id);
		try {
			const r = await api<{ ok: boolean; error?: string }>('POST', `/ai-keys/${k.id}/test`, {});
			if (r.ok) toast.success(`Key ${k.label} works`);
			else toast.error(`Key ${k.label} failed`, { description: r.error });
		} catch (e) {
			fail(e);
		} finally {
			busy.delete(k.id);
			testing.delete(k.id);
		}
	}

	// `PUT /settings` requires the two limits; send the current ones back unchanged.
	function setDefault(p: Provider) {
		guarded(p.id, async () => {
			const current = await api<Settings>('GET', '/settings');
			await api('PUT', '/settings', {
				default_provider_id: p.id,
				max_files_per_review: current.max_files_per_review,
				max_patch_lines_per_file: current.max_patch_lines_per_file
			});
			toast.success(`${p.name} is now the default provider`);
		});
	}

	function addProvider() {
		editProvider = null;
		providerOpen = true;
	}
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>AI Providers</Page.Title>
		<Page.Description>
			Configure LLM providers, model routing, and API key pools for code reviews.
		</Page.Description>
		{#if isAdmin}
			<Page.Actions>
				<Button disabled={!loaded} onclick={addProvider}><RiAddLine /> Add provider</Button>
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
							<Skeleton class="h-6 w-28" />
							<Skeleton class="h-5 w-20 rounded-full" />
						</div>
						<div class="flex flex-wrap gap-2 pt-1">
							<Skeleton class="h-6 w-44 rounded-md" />
							<Skeleton class="h-6 w-36 rounded-md" />
						</div>
						{#if isAdmin}
							<Section.Actions>
								<Skeleton class="h-5 w-8 rounded-full" />
								<Skeleton class="h-8 w-14 rounded-md" />
								<Skeleton class="size-8 rounded-md" />
							</Section.Actions>
						{/if}
					</Section.Header>
					<Section.Toolbar class="flex items-center justify-between gap-2">
						<Skeleton class="h-4 w-24" />
						{#if isAdmin}<Skeleton class="h-7 w-20 rounded-md" />{/if}
					</Section.Toolbar>
					<Section.Content flush>
						<RowsSkeleton columns={keyColumns} headers={keyHeaders} rows={i === 0 ? 2 : 1} />
					</Section.Content>
				</Section.Root>
			{/each}
		</div>
	{:else if providers.length === 0}
		<Empty.Root>
			<Empty.Header>
				<Empty.Title>No AI providers configured</Empty.Title>
				<Empty.Description>
					{isAdmin
						? 'Add an OpenAI, Anthropic, Gemini or OpenAI-compatible provider, then give it one or more API keys.'
						: 'An admin needs to add an AI provider.'}
				</Empty.Description>
			</Empty.Header>
			{#if isAdmin}
				<Empty.Content>
					<Button onclick={addProvider}><RiAddLine /> Add provider</Button>
				</Empty.Content>
			{/if}
		</Empty.Root>
	{:else}
		<div class="grid grid-cols-1 gap-6">
			{#each providers as p (p.id)}
				<ProviderCard
					provider={p}
					isDefault={settings?.default_provider_id === p.id}
					{isAdmin}
					isBusy={(id) => busy.has(id)}
					isTesting={(id) => testing.has(id)}
					onToggle={(v) =>
						guarded(p.id, () => api('PATCH', `/ai-providers/${p.id}`, { enabled: v }))}
					onEdit={() => {
						editProvider = p;
						providerOpen = true;
					}}
					onSetDefault={() => setDefault(p)}
					onDelete={() =>
						askDelete(
							p.id,
							`Delete provider ${p.name}?`,
							'Its keys are deleted too. A provider that is the default or used by a repository cannot be deleted.',
							`/ai-providers/${p.id}`
						)}
					onAddKey={() => {
						keyProviderId = p.id;
						editKey = null;
						keyOpen = true;
					}}
					onToggleKey={(k, v) =>
						guarded(k.id, () => api('PATCH', `/ai-keys/${k.id}`, { enabled: v }))}
					onTestKey={runTest}
					onEditKey={(k) => {
						keyProviderId = p.id;
						editKey = k;
						keyOpen = true;
					}}
					onDeleteKey={(k) =>
						askDelete(
							k.id,
							`Delete key ${k.label}?`,
							'Usage history is kept. This cannot be undone.',
							`/ai-keys/${k.id}`
						)}
				/>
			{/each}
		</div>
	{/if}
</Page.Root>

<ProviderDialog bind:open={providerOpen} provider={editProvider} onsaved={load} />
<AiKeyDialog bind:open={keyOpen} providerId={keyProviderId} aiKey={editKey} onsaved={load} />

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

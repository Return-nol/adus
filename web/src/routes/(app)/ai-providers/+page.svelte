<script lang="ts">
	import { SvelteSet } from 'svelte/reactivity';
	import { toast } from 'svelte-sonner';
	import { api, reload, toastError } from '#lib/api.js';
	import { Busy } from '#lib/busy.svelte.js';
	import { confirm } from '#lib/confirm.svelte.js';
	import { session } from '#lib/session.svelte.js';
	import AiKeyDialog from '#lib/components/ai-key-dialog.svelte';
	import ProviderCard from '#lib/components/ai-providers/provider-card.svelte';
	import * as Page from '#lib/components/page/index.js';
	import ProviderDialog, {
		type AiKey,
		type Provider
	} from '#lib/components/provider-dialog.svelte';
	import { putSettings } from '#lib/components/settings/form.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();

	const busy = new Busy();
	// Key ids being tested, so only their Test button says "Testing…".
	const testing = new SvelteSet<string>();

	let providerOpen = $state(false);
	let editProvider = $state.raw<Provider | null>(null);
	let keyOpen = $state(false);
	let keyProviderId = $state('');
	let editKey = $state.raw<AiKey | null>(null);

	// The server enforces admin too; this only hides/disables controls for role `user`.
	const isAdmin = $derived(session.user?.role === 'admin');

	// A 409 provider_in_use is toasted by `busy.run`.
	function askDelete(id: string, title: string, text: string, path: string) {
		confirm({ title, text, run: () => busy.run(id, () => api('DELETE', path)) });
	}

	async function runTest(k: AiKey) {
		if (busy.has(k.id) || testing.has(k.id)) return;
		testing.add(k.id);
		try {
			const r = await api<{ ok: boolean; error?: string }>('POST', `/ai-keys/${k.id}/test`, {});
			if (r.ok) toast.success(`Key ${k.label} works`);
			else toast.error(`Key ${k.label} failed`, { description: r.error });
		} catch (e) {
			toastError(e);
		} finally {
			testing.delete(k.id);
		}
	}

	function setDefault(p: Provider) {
		busy.run(p.id, async () => {
			await putSettings({ default_provider_id: p.id });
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
				<Button onclick={addProvider}><RiAddLine /> Add provider</Button>
			</Page.Actions>
		{/if}
	</Page.Header>

	{#if data.providers.length === 0}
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
			{#each data.providers as p (p.id)}
				<ProviderCard
					provider={p}
					isDefault={data.settings.default_provider_id === p.id}
					{isAdmin}
					isBusy={(id) => busy.has(id) || testing.has(id)}
					isTesting={(id) => testing.has(id)}
					onToggle={(v) =>
						busy.run(p.id, () => api('PATCH', `/ai-providers/${p.id}`, { enabled: v }))}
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
						busy.run(k.id, () => api('PATCH', `/ai-keys/${k.id}`, { enabled: v }))}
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

<ProviderDialog bind:open={providerOpen} provider={editProvider} onsaved={reload} />
<AiKeyDialog bind:open={keyOpen} providerId={keyProviderId} aiKey={editKey} onsaved={reload} />

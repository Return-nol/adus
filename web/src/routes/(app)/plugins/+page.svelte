<script lang="ts">
	import { invalidate } from '$app/navigation';
	import { api, PAGE_DATA } from '#lib/api.js';
	import { Busy } from '#lib/busy.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import type { Plugin, PluginStatus } from '#lib/components/plugins/types.js';
	import * as Rows from '#lib/components/rows/index.js';
	import * as Section from '#lib/components/section/index.js';
	import StatusPill, { type StatusTone } from '#lib/components/status-pill.svelte';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import type { PageProps } from './$types';

	/** Plugin, status, enabled. */
	const columns = 'minmax(0,1fr) 11rem 7rem';
	const headers = ['Plugin', 'Status', 'Enabled'];
	/** How often the list refetches while a plugin is installing. */
	const POLL_MS = 2000;

	const tones: Record<PluginStatus, StatusTone> = {
		not_installed: 'neutral',
		installing: 'warning',
		ready: 'success',
		failed: 'danger'
	};
	const labels: Record<PluginStatus, string> = {
		not_installed: 'Not installed',
		installing: 'Installing…',
		ready: 'Ready',
		failed: 'Failed'
	};

	let { data }: PageProps = $props();
	const plugins = $derived(data.plugins);
	const busy = new Busy();
	const installing = $derived(plugins.some((p) => p.status === 'installing'));

	// Silent background refetch until nothing is installing; the cleanup stops the timer.
	$effect(() => {
		if (!installing) return;
		const timer = setInterval(() => void invalidate(PAGE_DATA), POLL_MS);
		return () => clearInterval(timer);
	});

	// A failure is toasted and the switch snaps back because it reads `plugin.enabled` after the reload.
	function setEnabled(plugin: Plugin, enabled: boolean) {
		busy.run(plugin.id, () => api('PUT', `/plugins/${plugin.id}`, { enabled }));
	}
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>Plugins</Page.Title>
		<Page.Description>
			Optional add-ons for review agents. Turning one on installs it in the background.
		</Page.Description>
	</Page.Header>

	<Section.Root>
		<Section.Title class="sr-only">Plugins</Section.Title>
		<Section.Content flush>
			<Rows.Root {columns} aria-label="Plugins">
				<Rows.Header>
					{#each headers as h (h)}
						<Rows.Head>{h}</Rows.Head>
					{/each}
				</Rows.Header>
				{#each plugins as plugin (plugin.id)}
					<Rows.Row>
						<Rows.Cell variant="primary">
							<span class="flex min-w-0 flex-col gap-0.5">
								<span class="truncate text-[13px] font-medium" title={plugin.name}>
									{plugin.name}
								</span>
								<span class="text-xs text-muted-foreground">{plugin.description}</span>
								{#if plugin.status === 'failed' && plugin.error}
									<span class="text-xs break-words text-destructive">{plugin.error}</span>
								{/if}
							</span>
						</Rows.Cell>
						<Rows.Cell label="Status">
							<StatusPill tone={tones[plugin.status]} pulse={plugin.status === 'installing'}>
								{labels[plugin.status]}
								{#if plugin.status === 'ready' && plugin.version}
									<span class="font-mono">v{plugin.version}</span>
								{/if}
							</StatusPill>
						</Rows.Cell>
						<Rows.Cell label="Enabled">
							<Switch
								aria-label={`Enable ${plugin.name}`}
								disabled={busy.has(plugin.id)}
								bind:checked={() => plugin.enabled, (on) => setEnabled(plugin, on)}
							/>
						</Rows.Cell>
					</Rows.Row>
				{:else}
					<Rows.Empty>No plugins are available.</Rows.Empty>
				{/each}
			</Rows.Root>
		</Section.Content>
	</Section.Root>
</Page.Root>

<script lang="ts" module>
	/** Desktop grid: label, key, status, cooldown, enabled, actions. */
	export const keyColumns = 'minmax(0,1fr) 7rem 8.5rem 9rem 5rem 11rem';
	export const keyHeaders = ['Label', 'Key', 'Status', 'Cooldown', 'Enabled', ''];
</script>

<script lang="ts">
	import MetaChip from '#lib/components/meta-chip.svelte';
	import { kindLabel, type AiKey, type Provider } from '#lib/components/provider-dialog.svelte';
	import * as Rows from '#lib/components/rows/index.js';
	import * as Section from '#lib/components/section/index.js';
	import StatusPill from '#lib/components/status-pill.svelte';
	import * as Alert from '#lib/components/ui/alert/index.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { cn } from '#lib/utils.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiErrorWarningLine from 'remixicon-svelte/icons/error-warning-line';
	import RiLoader4Line from 'remixicon-svelte/icons/loader-4-line';
	import RiMore2Line from 'remixicon-svelte/icons/more-2-line';
	import RiPencilLine from 'remixicon-svelte/icons/pencil-line';
	import RiStarFill from 'remixicon-svelte/icons/star-fill';

	let {
		provider: p,
		isDefault,
		isAdmin,
		isBusy,
		isTesting,
		onToggle,
		onEdit,
		onSetDefault,
		onDelete,
		onAddKey,
		onToggleKey,
		onTestKey,
		onEditKey,
		onDeleteKey
	}: {
		provider: Provider;
		isDefault: boolean;
		isAdmin: boolean;
		/** A request for this provider or key id is in flight; its controls are disabled. */
		isBusy: (id: string) => boolean;
		isTesting: (id: string) => boolean;
		onToggle: (enabled: boolean) => void;
		onEdit: () => void;
		onSetDefault: () => void;
		onDelete: () => void;
		onAddKey: () => void;
		onToggleKey: (key: AiKey, enabled: boolean) => void;
		onTestKey: (key: AiKey) => void;
		onEditKey: (key: AiKey) => void;
		onDeleteKey: (key: AiKey) => void;
	} = $props();

	const status = {
		ok: { tone: 'success', label: 'Valid' },
		rate_limited: { tone: 'warning', label: 'Rate limited' },
		invalid: { tone: 'danger', label: 'Invalid' }
	} as const;

	// An enabled provider with no usable key fails every review routed to it.
	const noUsableKey = $derived(p.enabled && !p.keys.some((k) => k.enabled && k.status === 'ok'));

	/** `until 14:32` today, with the date otherwise; null once the cooldown has passed. */
	function cooldown(k: AiKey): string | null {
		if (!k.cooldown_until) return null;
		const until = new Date(k.cooldown_until);
		const now = new Date();
		if (until <= now) return null;
		const sameDay = until.toDateString() === now.toDateString();
		return `until ${sameDay ? until.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : until.toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}`;
	}
</script>

<Section.Root>
	<Section.Header class="gap-y-1">
		<Section.Title class="text-lg">
			{p.name}
			<Badge variant="secondary">{kindLabel[p.kind]}</Badge>
			{#if isDefault}
				<Badge variant="outline" class="border-primary/30 bg-primary/10 text-primary">
					<RiStarFill /> Default
				</Badge>
			{/if}
			{#if !p.enabled}<Badge variant="secondary" class="text-muted-foreground">Disabled</Badge>{/if}
		</Section.Title>
		<Section.Description class="flex flex-wrap items-center gap-2 pt-2">
			{#if p.base_url}<MetaChip label="Endpoint" value={p.base_url} />{/if}
			<MetaChip label="Primary" value={p.primary_model}>
				<span class="text-destructive">not set — edit to choose a model</span>
			</MetaChip>
			<MetaChip label="Fast" value={p.fast_model}>
				<span class="text-muted-foreground italic">uses primary</span>
			</MetaChip>
		</Section.Description>
		{#if isAdmin}
			<Section.Actions>
				<Switch
					aria-label={`Enabled: ${p.name}`}
					disabled={isBusy(p.id)}
					bind:checked={() => p.enabled, onToggle}
				/>
				<Button variant="outline" size="sm" disabled={isBusy(p.id)} onclick={onEdit}>Edit</Button>
				<DropdownMenu.Root>
					<DropdownMenu.Trigger disabled={isBusy(p.id)}>
						{#snippet child({ props })}
							<Button
								{...props}
								variant="outline"
								size="icon-sm"
								aria-label={`More actions for ${p.name}`}
							>
								<RiMore2Line />
							</Button>
						{/snippet}
					</DropdownMenu.Trigger>
					<DropdownMenu.Content align="end" class="w-48">
						<DropdownMenu.Item disabled={isDefault} onSelect={onSetDefault}>
							<RiStarFill class="text-primary" />
							{isDefault ? 'Default provider' : 'Set as default'}
						</DropdownMenu.Item>
						<DropdownMenu.Separator />
						<DropdownMenu.Item variant="destructive" onSelect={onDelete}>
							<RiDeleteBinLine /> Delete provider
						</DropdownMenu.Item>
					</DropdownMenu.Content>
				</DropdownMenu.Root>
			</Section.Actions>
		{/if}
	</Section.Header>

	<div class={cn('transition-opacity duration-200', !p.enabled && 'opacity-50')}>
		{#if noUsableKey}
			<Alert.Root variant="destructive" class="mx-(--card-spacing) mt-4 w-auto">
				<RiErrorWarningLine />
				<Alert.Title>No active valid keys</Alert.Title>
				<Alert.Description>
					Reviews routed to this provider will fail. Test an existing key or add a new one.
				</Alert.Description>
			</Alert.Root>
		{/if}

		<Section.Toolbar class="flex items-center justify-between gap-2">
			<h3 class="text-xs font-semibold tracking-[0.06em] text-muted-foreground uppercase">
				API keys <span class="font-mono font-normal">({p.keys.length})</span>
			</h3>
			{#if isAdmin}
				<Button variant="outline" size="xs" class="h-7 px-2.5" onclick={onAddKey}>
					<RiAddLine /> Add key
				</Button>
			{/if}
		</Section.Toolbar>

		<Section.Content flush>
			<Rows.Root columns={keyColumns} aria-label={`${p.name} API keys`}>
				<Rows.Header>
					{#each keyHeaders as h, i (i)}
						<Rows.Head class={h ? '' : 'text-right'}>{h || 'Actions'}</Rows.Head>
					{/each}
				</Rows.Header>
				{#each p.keys as k (k.id)}
					{@const until = cooldown(k)}
					<Rows.Row inactive={!k.enabled}>
						<Rows.Cell variant="primary">
							<span class="truncate text-[13px] font-medium text-foreground">{k.label}</span>
						</Rows.Cell>
						<Rows.Cell label="Key">
							<code class="w-fit rounded bg-muted px-1.5 py-0.5 font-mono text-xs text-foreground">
								••••{k.key_last4}
							</code>
						</Rows.Cell>
						<Rows.Cell label="Status">
							<StatusPill tone={status[k.status].tone}>{status[k.status].label}</StatusPill>
						</Rows.Cell>
						<Rows.Cell label="Cooldown">
							<span
								class={cn(
									'font-mono text-xs',
									until ? 'font-medium text-warning' : 'text-muted-foreground'
								)}
							>
								{until ?? '—'}
							</span>
						</Rows.Cell>
						<Rows.Cell label="Enabled">
							<Switch
								aria-label={`Enabled: ${k.label}`}
								disabled={!isAdmin || isBusy(k.id)}
								bind:checked={() => k.enabled, (v) => onToggleKey(k, v)}
							/>
						</Rows.Cell>
						<Rows.Cell variant="actions">
							{#if isAdmin}
								<Button
									variant="outline"
									size="xs"
									class="h-7 px-2.5"
									disabled={isBusy(k.id)}
									onclick={() => onTestKey(k)}
								>
									{#if isTesting(k.id)}
										<RiLoader4Line class="animate-spin" /> Testing…
									{:else}
										Test
									{/if}
								</Button>
								<Button
									variant="ghost"
									size="icon-sm"
									class="text-muted-foreground"
									disabled={isBusy(k.id)}
									aria-label={`Edit ${k.label}`}
									onclick={() => onEditKey(k)}
								>
									<RiPencilLine />
								</Button>
								<Button
									variant="ghost"
									size="icon-sm"
									class="text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
									disabled={isBusy(k.id)}
									aria-label={`Delete ${k.label}`}
									onclick={() => onDeleteKey(k)}
								>
									<RiDeleteBinLine />
								</Button>
							{/if}
						</Rows.Cell>
					</Rows.Row>
				{:else}
					<Rows.Empty>
						No API keys yet.{#if isAdmin}
							Use <span class="font-medium text-foreground">Add key</span> to add one.{/if}
					</Rows.Empty>
				{/each}
			</Rows.Root>
		</Section.Content>
	</div>
</Section.Root>

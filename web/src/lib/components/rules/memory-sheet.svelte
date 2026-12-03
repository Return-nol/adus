<script lang="ts">
	import { tick } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError, toastError } from '#lib/api.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiExternalLinkLine from 'remixicon-svelte/icons/external-link-line';
	import { kindLabel, prLink, sourceLabel, type Memory, type MemoryKind } from './knowledge.js';

	// Right slide-over editor for one memory. `memory` set = edit it (`approve`: edit a pending one
	// and approve it); null = create one in `repositoryId` (null = global). Optional details stay
	// collapsed behind "+ Add …" pills until they have a value or are added.
	let {
		open = $bindable(false),
		memory,
		repositoryId,
		approve = false,
		scopeLabel,
		onsaved,
		ondelete
	}: {
		open: boolean;
		memory: Memory | null;
		repositoryId: string | null;
		approve?: boolean;
		/** The scope the memory lives in, shown next to the title. */
		scopeLabel: string;
		onsaved: () => void;
		/** Asks the page to confirm and delete the memory being edited. */
		ondelete?: (memory: Memory) => void;
	} = $props();

	type Detail = 'context' | 'reason' | 'resolution';
	const details: { key: Detail; label: string; placeholder: string }[] = [
		{ key: 'context', label: 'Context', placeholder: 'Where this applies, e.g. a module or flow…' },
		{ key: 'reason', label: 'Reason', placeholder: 'Why it matters or what issue it prevents…' },
		{ key: 'resolution', label: 'Resolution', placeholder: 'The recommended fix or code pattern…' }
	];

	let busy = $state(false);
	// A fresh form each time the sheet opens or closes (the derived reads `open`), seeded from the
	// memory being edited; `$state` inside keeps it a mutable proxy for `bind:value`.
	const form = $derived.by(() => {
		void open;
		const fresh = $state({
			content: memory?.content ?? '',
			kind: memory?.kind ?? ('convention' as MemoryKind),
			enabled: memory?.enabled ?? true,
			context: memory?.context ?? '',
			reason: memory?.reason ?? '',
			resolution: memory?.resolution ?? '',
			show: {
				context: Boolean(memory?.context),
				reason: Boolean(memory?.reason),
				resolution: Boolean(memory?.resolution)
			},
			error: ''
		});
		return fresh;
	});

	const editing = $derived(memory !== null && !approve);
	// A pending memory is not in reviews yet, and creating one takes no `enabled`.
	const showEnabled = $derived(editing && memory?.status === 'active');
	const link = $derived(memory ? prLink(memory) : null);
	const collapsed = $derived(details.filter((d) => !form.show[d.key]));
	const title = $derived(approve ? 'Edit and Approve' : memory ? 'Edit' : 'Add');

	async function addDetail(key: Detail) {
		form.show[key] = true;
		await tick();
		document.getElementById(`m-${key}`)?.focus();
	}

	function removeDetail(key: Detail) {
		form[key] = '';
		form.show[key] = false;
	}

	function optionalText(value: string): string | null {
		const trimmed = value.trim();
		return trimmed.length > 0 ? trimmed : null;
	}

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		form.error = '';
		const { content, kind } = form;
		const nextContext = optionalText(form.context);
		const nextReason = optionalText(form.reason);
		const nextResolution = optionalText(form.resolution);
		try {
			if (memory && approve) {
				const curatedChanged =
					kind !== memory.kind ||
					nextContext !== (memory.context ?? null) ||
					nextReason !== (memory.reason ?? null) ||
					nextResolution !== (memory.resolution ?? null);
				if (curatedChanged) {
					await api('PATCH', `/memories/${memory.id}`, {
						kind,
						context: nextContext,
						reason: nextReason,
						resolution: nextResolution
					});
				}
				await api('POST', `/memories/${memory.id}/approve`, { content });
			} else if (memory) {
				await api('PATCH', `/memories/${memory.id}`, {
					content,
					kind,
					context: nextContext,
					reason: nextReason,
					resolution: nextResolution,
					...(form.enabled !== memory.enabled && { enabled: form.enabled })
				});
			} else {
				await api('POST', '/memories', {
					content,
					scope: repositoryId ? 'repo' : 'global',
					repository_id: repositoryId,
					kind,
					context: nextContext,
					reason: nextReason,
					resolution: nextResolution
				});
			}
			open = false;
			toast.success(
				approve ? 'Memory approved' : memory ? 'Memory updated' : `Memory added to ${scopeLabel}`
			);
			onsaved();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'validation_error') form.error = e.message;
			else toastError(e);
		} finally {
			busy = false;
		}
	}
</script>

<Sheet.Root bind:open>
	<Sheet.Content side="right" class="gap-0 data-[side=right]:w-full data-[side=right]:sm:max-w-140">
		<form class="flex min-h-0 flex-1 flex-col" onsubmit={submit}>
			<Sheet.Header class="shrink-0 border-b border-border/80 px-5 py-4 pr-12">
				<Sheet.Title class="flex flex-wrap items-center gap-2">
					{title} Memory
					<Badge variant="outline" class="max-w-full truncate font-mono font-normal">
						{scopeLabel}
					</Badge>
				</Sheet.Title>
				<Sheet.Description class="sr-only">
					The note and optional details the reviewer uses for this memory.
				</Sheet.Description>
			</Sheet.Header>

			<div class="min-h-0 flex-1 space-y-5 overflow-y-auto p-5">
				<div class="grid items-end gap-3 sm:grid-cols-2">
					<div class="grid gap-1.5">
						<Label>Kind</Label>
						<Select.Root type="single" bind:value={form.kind}>
							<Select.Trigger class="w-full" aria-label="Kind">
								{kindLabel[form.kind]}
							</Select.Trigger>
							<Select.Content>
								{#each Object.entries(kindLabel) as [value, label] (value)}
									<Select.Item {value} {label}>{label}</Select.Item>
								{/each}
							</Select.Content>
						</Select.Root>
					</div>
					{#if showEnabled}
						<label
							class="flex h-9 items-center justify-between gap-3 rounded-sm border border-border px-3"
						>
							<span class="text-sm font-medium">Active in reviews</span>
							<Switch bind:checked={form.enabled} />
						</label>
					{/if}
				</div>

				<div class="grid gap-1.5">
					<div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
						<Label for="m-content">Memory note</Label>
						<span class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
							{memory ? sourceLabel[memory.source] : 'Manual'}
							{#if link}
								<span aria-hidden="true">·</span>
								<a
									href={link.href}
									target="_blank"
									rel="noopener noreferrer"
									class="inline-flex items-center gap-0.5 font-mono font-medium text-primary underline-offset-4 hover:underline"
								>
									{link.label}
									<RiExternalLinkLine class="size-3" aria-hidden="true" />
								</a>
							{/if}
						</span>
					</div>
					<Textarea
						id="m-content"
						required
						class="min-h-32"
						maxlength={2000}
						placeholder="Describe the convention, exception or fix pattern…"
						bind:value={form.content}
					/>
				</div>

				{#each details as d (d.key)}
					{#if form.show[d.key]}
						<div class="grid gap-1.5">
							<div class="flex items-center justify-between">
								<Label for={`m-${d.key}`}>{d.label}</Label>
								<button
									type="button"
									class="text-xs font-medium text-muted-foreground transition-colors hover:text-destructive"
									aria-label={`Remove ${d.label.toLowerCase()}`}
									onclick={() => removeDetail(d.key)}
								>
									Remove
								</button>
							</div>
							<Textarea
								id={`m-${d.key}`}
								class="min-h-24"
								maxlength={2000}
								placeholder={d.placeholder}
								bind:value={form[d.key]}
							/>
						</div>
					{/if}
				{/each}

				{#if collapsed.length > 0}
					<div class="space-y-2 pt-1">
						<div class="text-xs font-medium text-muted-foreground">Optional details</div>
						<div class="flex flex-wrap items-center gap-2">
							{#each collapsed as d (d.key)}
								<button
									type="button"
									class="inline-flex h-8 items-center gap-1 rounded-full border border-dashed border-input px-3 text-xs font-medium text-muted-foreground transition-colors hover:border-primary/50 hover:bg-muted/60 hover:text-foreground"
									onclick={() => addDetail(d.key)}
								>
									<RiAddLine class="size-3.5" aria-hidden="true" />
									Add {d.label.toLowerCase()}
								</button>
							{/each}
						</div>
					</div>
				{/if}

				{#if form.error}<p role="alert" class="text-sm text-destructive">{form.error}</p>{/if}
			</div>

			<Sheet.Footer class="flex-row items-center justify-between px-5 py-3.5">
				<div>
					{#if editing && memory && ondelete}
						<Button
							type="button"
							variant="ghost"
							class="text-destructive hover:bg-destructive/10 hover:text-destructive"
							disabled={busy}
							onclick={() => ondelete(memory)}
						>
							<RiDeleteBinLine aria-hidden="true" />
							Delete
						</Button>
					{/if}
				</div>
				<div class="flex items-center gap-2">
					<Button type="button" variant="outline" onclick={() => (open = false)}>Cancel</Button>
					<Button type="submit" disabled={busy}>
						{approve ? 'Approve' : memory ? 'Save memory' : 'Add memory'}
					</Button>
				</div>
			</Sheet.Footer>
		</form>
	</Sheet.Content>
</Sheet.Root>

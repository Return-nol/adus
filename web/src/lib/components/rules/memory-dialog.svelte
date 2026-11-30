<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { kindLabel, type Memory, type MemoryKind } from './knowledge.js';

	// `memory` set = edit its content (`approve`: edit a pending one and approve it);
	// null = create one in `repositoryId` (null = global).
	let {
		open = $bindable(false),
		memory,
		repositoryId,
		approve = false,
		scopeLabel,
		onsaved
	}: {
		open: boolean;
		memory: Memory | null;
		repositoryId: string | null;
		approve?: boolean;
		/** The scope the memory lives in, shown next to the title. */
		scopeLabel: string;
		onsaved: () => void;
	} = $props();

	let busy = $state(false);
	// A fresh form each time the dialog opens or closes (the derived reads `open`), seeded from the
	// memory being edited; `$state` inside keeps it a mutable proxy for `bind:value`.
	const form = $derived.by(() => {
		void open;
		const fresh = $state({
			content: memory?.content ?? '',
			kind: memory?.kind ?? ('convention' as MemoryKind),
			context: memory?.context ?? '',
			reason: memory?.reason ?? '',
			resolution: memory?.resolution ?? '',
			error: ''
		});
		return fresh;
	});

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
					resolution: nextResolution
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
			else toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
		} finally {
			busy = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="max-h-[90vh] overflow-y-auto">
		<Dialog.Header>
			<Dialog.Title class="flex flex-wrap items-center gap-2">
				{approve ? 'Edit and approve memory' : memory ? 'Edit memory' : 'Add memory'}
				<Badge variant="outline" class="font-mono font-normal">{scopeLabel}</Badge>
			</Dialog.Title>
		</Dialog.Header>
		<form class="grid gap-4" onsubmit={submit}>
			<div class="grid gap-2">
				<Label for="m-content">Memory note</Label>
				<Textarea
					id="m-content"
					required
					rows={3}
					maxlength={2000}
					placeholder="e.g. Never return raw database errors from resolvers; wrap them first."
					bind:value={form.content}
				/>
			</div>
			<div class="grid gap-2">
				<Label>Kind</Label>
				<Select.Root type="single" bind:value={form.kind}>
					<Select.Trigger class="w-full" aria-label="Kind">{kindLabel[form.kind]}</Select.Trigger>
					<Select.Content>
						{#each Object.entries(kindLabel) as [value, label] (value)}
							<Select.Item {value} {label}>{label}</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
			</div>
			<div class="grid gap-2">
				<Label for="m-context">Context (optional)</Label>
				<Textarea id="m-context" rows={2} maxlength={2000} bind:value={form.context} />
			</div>
			<div class="grid gap-2">
				<Label for="m-reason">Reason (optional)</Label>
				<Textarea id="m-reason" rows={2} maxlength={2000} bind:value={form.reason} />
			</div>
			<div class="grid gap-2">
				<Label for="m-resolution">Resolution (optional)</Label>
				<Textarea id="m-resolution" rows={2} maxlength={2000} bind:value={form.resolution} />
			</div>
			{#if form.error}<p role="alert" class="text-sm text-destructive">{form.error}</p>{/if}
			<Dialog.Footer>
				<Button type="button" variant="outline" onclick={() => (open = false)}>Cancel</Button>
				<Button type="submit" disabled={busy}>
					{approve ? 'Approve' : memory ? 'Save changes' : 'Add memory'}
				</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>

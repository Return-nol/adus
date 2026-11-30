<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as Dialog from '#lib/components/ui/dialog/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import { severities, severityLabel, type Rule, type Severity } from './knowledge.js';

	// `rule` set = edit it; null = create one in `repositoryId` (null = global).
	let {
		open = $bindable(false),
		rule,
		repositoryId,
		scopeLabel,
		onsaved
	}: {
		open: boolean;
		rule: Rule | null;
		repositoryId: string | null;
		/** The scope the rule lives in, shown next to the title. */
		scopeLabel: string;
		onsaved: () => void;
	} = $props();

	const severityOptions = severities.map((s) => ({ value: s, label: severityLabel[s] }));

	let busy = $state(false);
	// A fresh form each time the dialog opens or closes (the derived reads `open`), seeded from the
	// rule being edited; `$state` inside keeps it a mutable proxy for `bind:value`.
	const form = $derived.by(() => {
		void open;
		const fresh = $state({
			title: rule?.title ?? '',
			severity: rule?.severity ?? ('warning' as Severity),
			pathGlob: rule?.path_glob ?? '',
			body: rule?.body ?? '',
			globError: '',
			formError: ''
		});
		return fresh;
	});

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		busy = true;
		form.globError = '';
		form.formError = '';
		try {
			// An empty glob clears it on edit and means "all files" on create.
			const fields = {
				title: form.title,
				body: form.body,
				severity: form.severity,
				path_glob: form.pathGlob.trim()
			};
			if (rule) {
				await api('PATCH', `/rules/${rule.id}`, fields);
			} else {
				await api('POST', '/rules', {
					...fields,
					scope: repositoryId ? 'repo' : 'global',
					repository_id: repositoryId
				});
			}
			open = false;
			toast.success(rule ? 'Rule updated' : `Rule added to ${scopeLabel}`);
			onsaved();
		} catch (e) {
			if (e instanceof ApiError && e.code === 'invalid_glob') form.globError = e.message;
			else if (e instanceof ApiError && e.code === 'validation_error') form.formError = e.message;
			else toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
		} finally {
			busy = false;
		}
	}
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="sm:max-w-lg">
		<Dialog.Header>
			<Dialog.Title class="flex flex-wrap items-center gap-2">
				{rule ? 'Edit review rule' : 'Add review rule'}
				<Badge variant="outline" class="font-mono font-normal">{scopeLabel}</Badge>
			</Dialog.Title>
		</Dialog.Header>
		<form class="grid gap-4" onsubmit={submit}>
			<div class="grid gap-2">
				<Label for="r-title">Rule title</Label>
				<Input
					id="r-title"
					required
					maxlength={200}
					placeholder="e.g. Enforce context propagation in Go handlers"
					bind:value={form.title}
				/>
			</div>
			<div class="grid gap-4 sm:grid-cols-2">
				<div class="grid content-start gap-2">
					<Label for="r-glob">
						Path glob <span class="font-normal text-muted-foreground">(optional)</span>
					</Label>
					<Input
						id="r-glob"
						class="font-mono text-xs"
						maxlength={500}
						placeholder="src/**/*.rs"
						aria-invalid={form.globError ? true : undefined}
						aria-describedby="r-glob-hint"
						bind:value={form.pathGlob}
					/>
					<p id="r-glob-hint" class="text-xs text-muted-foreground">Leave empty for all files.</p>
					{#if form.globError}
						<p role="alert" class="text-sm text-destructive">{form.globError}</p>
					{/if}
				</div>
				<div class="grid content-start gap-2">
					<span class="text-sm leading-none font-medium select-none">Severity</span>
					<SegmentedControl
						bind:value={form.severity}
						options={severityOptions}
						class="w-full [&>button]:flex-1 [&>button]:justify-center"
						aria-label="Severity"
					/>
				</div>
			</div>
			<div class="grid gap-2">
				<Label for="r-body">Instruction prompt</Label>
				<Textarea
					id="r-body"
					required
					rows={6}
					maxlength={10000}
					placeholder="Describe what Adus should look for and how it should report violations…"
					bind:value={form.body}
				/>
			</div>
			{#if form.formError}
				<p role="alert" class="text-sm text-destructive">{form.formError}</p>
			{/if}
			<Dialog.Footer>
				<Button type="button" variant="outline" onclick={() => (open = false)}>Cancel</Button>
				<Button type="submit" disabled={busy}>{rule ? 'Save changes' : 'Create rule'}</Button>
			</Dialog.Footer>
		</form>
	</Dialog.Content>
</Dialog.Root>

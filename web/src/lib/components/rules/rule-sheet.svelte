<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api, ApiError, toastError } from '#lib/api.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { Textarea } from '#lib/components/ui/textarea/index.js';
	import RiDeleteBinLine from 'remixicon-svelte/icons/delete-bin-line';
	import { severities, severityLabel, type Rule, type Severity } from './knowledge.js';

	// Right slide-over editor for one review rule. `rule` set = edit it; null = create one in
	// `repositoryId` (null = global).
	let {
		open = $bindable(false),
		rule,
		repositoryId,
		scopeLabel,
		onsaved,
		ondelete
	}: {
		open: boolean;
		rule: Rule | null;
		repositoryId: string | null;
		/** The scope the rule lives in, shown next to the title. */
		scopeLabel: string;
		onsaved: () => void;
		/** Asks the page to confirm and delete the rule being edited. */
		ondelete?: (rule: Rule) => void;
	} = $props();

	const BODY_MAX = 10_000;
	const severityOptions = severities.map((s) => ({ value: s, label: severityLabel[s] }));
	const severityHint: Record<Severity, string> = {
		critical: 'Findings are posted as Critical, and matching files always get a full review.',
		warning: 'Findings from this rule are posted as Warning.',
		info: 'Findings from this rule are posted as Info.'
	};

	let busy = $state(false);
	// A fresh form each time the sheet opens or closes (the derived reads `open`), seeded from the
	// rule being edited; `$state` inside keeps it a mutable proxy for `bind:value`.
	const form = $derived.by(() => {
		void open;
		const fresh = $state({
			title: rule?.title ?? '',
			severity: rule?.severity ?? ('warning' as Severity),
			pathGlob: rule?.path_glob ?? '',
			body: rule?.body ?? '',
			enabled: rule?.enabled ?? true,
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
				await api('PATCH', `/rules/${rule.id}`, {
					...fields,
					...(form.enabled !== rule.enabled && { enabled: form.enabled })
				});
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
			else toastError(e);
		} finally {
			busy = false;
		}
	}
</script>

<Sheet.Root bind:open>
	<Sheet.Content
		side="right"
		class="gap-0 data-[side=right]:w-full data-[side=right]:sm:max-w-[560px]"
	>
		<form class="flex min-h-0 flex-1 flex-col" onsubmit={submit}>
			<Sheet.Header class="shrink-0 border-b border-border/80 px-5 py-4 pr-12">
				<Sheet.Title class="flex flex-wrap items-center gap-2">
					{rule ? 'Edit' : 'Add'} Review Rule
					<Badge variant="outline" class="max-w-full truncate font-mono font-normal">
						{scopeLabel}
					</Badge>
				</Sheet.Title>
				<Sheet.Description class="sr-only">
					What Adus checks for, which files it applies to and how severe a violation is.
				</Sheet.Description>
			</Sheet.Header>

			<div class="min-h-0 flex-1 space-y-5 overflow-y-auto p-5">
				<div class="grid gap-1.5">
					<Label for="r-title">Rule title</Label>
					<Input
						id="r-title"
						required
						maxlength={200}
						placeholder="e.g. Enforce context propagation in Go handlers"
						bind:value={form.title}
					/>
				</div>

				{#if rule}
					<label
						class="flex h-9 items-center justify-between gap-3 rounded-sm border border-border px-3"
					>
						<span class="text-sm font-medium">Active in reviews</span>
						<Switch bind:checked={form.enabled} />
					</label>
				{/if}

				<div class="grid gap-1.5">
					<span class="text-sm leading-none font-medium select-none">Severity</span>
					<SegmentedControl
						bind:value={form.severity}
						options={severityOptions}
						class="w-full [&>button]:flex-1 [&>button]:justify-center"
						aria-label="Severity"
						aria-describedby="r-severity-hint"
					/>
					<p id="r-severity-hint" class="text-xs text-muted-foreground">
						{severityHint[form.severity]}
					</p>
				</div>

				<div class="grid gap-1.5">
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
					{#if form.globError}
						<p role="alert" class="text-sm text-destructive">{form.globError}</p>
					{:else}
						<p id="r-glob-hint" class="text-xs text-muted-foreground">
							Leave empty for all files. Use <code class="font-mono">**</code> for any folders, e.g.
							<code class="font-mono">web/**/*.svelte</code>.
						</p>
					{/if}
				</div>

				<div class="grid gap-1.5">
					<div class="flex items-center justify-between gap-3">
						<Label for="r-body">Instruction prompt</Label>
						<span class="text-xs text-muted-foreground tabular-nums" aria-live="polite">
							{form.body.length.toLocaleString()} / {BODY_MAX.toLocaleString()}
						</span>
					</div>
					<Textarea
						id="r-body"
						required
						class="min-h-48"
						maxlength={BODY_MAX}
						placeholder="Describe what Adus should look for and how it should report violations…"
						bind:value={form.body}
					/>
				</div>

				{#if form.formError}
					<p role="alert" class="text-sm text-destructive">{form.formError}</p>
				{/if}
			</div>

			<Sheet.Footer class="flex-row items-center justify-between px-5 py-3.5">
				<div>
					{#if rule && ondelete}
						<Button
							type="button"
							variant="ghost"
							class="text-destructive hover:bg-destructive/10 hover:text-destructive"
							disabled={busy}
							onclick={() => ondelete(rule)}
						>
							<RiDeleteBinLine aria-hidden="true" />
							Delete
						</Button>
					{/if}
				</div>
				<div class="flex items-center gap-2">
					<Button type="button" variant="outline" onclick={() => (open = false)}>Cancel</Button>
					<Button type="submit" disabled={busy}>{rule ? 'Save rule' : 'Create rule'}</Button>
				</div>
			</Sheet.Footer>
		</form>
	</Sheet.Content>
</Sheet.Root>

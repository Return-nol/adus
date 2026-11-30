<script lang="ts">
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import SearchInput from '#lib/components/search-input.svelte';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import { cn } from '#lib/utils.js';
	import RiCloseLine from 'remixicon-svelte/icons/close-line';
	import RiCodeSSlashLine from 'remixicon-svelte/icons/code-s-slash-line';
	import RiErrorWarningLine from 'remixicon-svelte/icons/error-warning-line';
	import RiListUnordered from 'remixicon-svelte/icons/list-unordered';

	let {
		text = $bindable(),
		patterns,
		isDefault,
		changed,
		busy,
		error,
		onReset
	}: {
		/** The list as one pattern per line; the page owns it. */
		text: string;
		/** `text` parsed: trimmed, empties and duplicates dropped. */
		patterns: string[];
		isDefault: boolean;
		changed: boolean;
		busy: boolean;
		error: string;
		onReset: () => void;
	} = $props();

	let mode = $state<'list' | 'raw'>('list');
	let filter = $state('');
	let newPattern = $state('');
	let notice = $state('');
	let noticeTimer: ReturnType<typeof setTimeout> | undefined;
	// The textarea's scroll offset; the line-number gutter is shifted by it to stay aligned.
	let rawScrollTop = $state(0);

	const query = $derived(filter.trim().toLowerCase());
	const shown = $derived(
		patterns
			.map((pattern, index) => ({ pattern, index }))
			.filter((p) => p.pattern.toLowerCase().includes(query))
	);
	const lineNumbers = $derived(
		Array.from({ length: Math.max(1, text.split('\n').length) }, (_, i) => i + 1)
	);

	function showNotice(message: string) {
		notice = message;
		clearTimeout(noticeTimer);
		noticeTimer = setTimeout(() => (notice = ''), 2600);
	}

	function add() {
		const value = newPattern.trim();
		if (!value) return;
		if (patterns.includes(value)) {
			showNotice(`"${value}" is already in the list.`);
			return;
		}
		text = [value, ...patterns].join('\n');
		newPattern = '';
		notice = '';
	}

	function remove(index: number) {
		text = patterns.filter((_, i) => i !== index).join('\n');
	}
</script>

<div class="grid min-w-0 grid-cols-1 gap-3">
	<div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
		<div class="flex flex-wrap items-center gap-2">
			<Label for={mode === 'raw' ? 's-ignore-raw' : 's-ignore-add'}>Ignored files</Label>
			<Badge variant="outline" class="font-mono text-muted-foreground">
				{patterns.length}
				{patterns.length === 1 ? 'pattern' : 'patterns'}
			</Badge>
			{#if isDefault && !changed}<Badge variant="secondary">Using defaults</Badge>{/if}
		</div>
		<div class="flex items-center gap-2">
			<SegmentedControl
				bind:value={mode}
				aria-label="Editor mode"
				options={[
					{ value: 'list', label: 'List', icon: RiListUnordered },
					{ value: 'raw', label: 'Raw', icon: RiCodeSSlashLine }
				]}
			/>
			<Button
				type="button"
				variant="outline"
				size="sm"
				disabled={busy || (isDefault && !changed)}
				onclick={onReset}
			>
				Reset to defaults
			</Button>
		</div>
	</div>

	{#if mode === 'list'}
		<div class="grid gap-2.5 sm:grid-cols-2">
			<SearchInput
				bind:value={filter}
				placeholder="Filter patterns…"
				aria-label="Filter patterns"
			/>
			<div class="flex min-w-0 gap-1.5">
				<Input
					id="s-ignore-add"
					class="min-w-0 flex-1 font-mono"
					placeholder="Add pattern (e.g. **/*.log)"
					spellcheck={false}
					bind:value={newPattern}
					onkeydown={(e) => {
						if (e.key === 'Enter') {
							e.preventDefault();
							add();
						}
					}}
				/>
				<Button type="button" class="shrink-0" disabled={!newPattern.trim()} onclick={add}>
					Add
				</Button>
			</div>
		</div>

		{#if notice}
			<p class="flex items-center gap-1.5 text-xs text-muted-foreground" role="status">
				<RiErrorWarningLine class="size-3.5 shrink-0 text-primary" />
				<span class="min-w-0 break-all">{notice}</span>
			</p>
		{/if}

		<div class="overflow-hidden rounded-xl border border-border bg-background">
			<div class="h-64 divide-y divide-border/60 overflow-y-auto sm:h-72">
				{#if shown.length === 0}
					<div
						class="flex h-full flex-col items-center justify-center gap-1.5 p-6 text-center text-xs text-muted-foreground"
					>
						{#if patterns.length === 0}
							<span>No patterns. Every file is reviewed.</span>
						{:else}
							<span class="break-all">No patterns match <code>{filter.trim()}</code></span>
							<button
								type="button"
								class="font-medium text-primary hover:underline"
								onclick={() => (filter = '')}
							>
								Clear filter
							</button>
						{/if}
					</div>
				{:else}
					{#each shown as item (item.pattern)}
						<div
							class="group flex items-center justify-between gap-2 py-0.5 pr-1.5 pl-3 hover:bg-muted/60"
						>
							<div class="flex min-w-0 items-center gap-3">
								<span
									class="w-7 shrink-0 text-right font-mono text-[11px] text-muted-foreground/70 select-none"
								>
									{item.index + 1}
								</span>
								<span class="truncate font-mono text-xs text-foreground" title={item.pattern}>
									{item.pattern}
								</span>
							</div>
							<button
								type="button"
								class="inline-flex size-8 shrink-0 items-center justify-center rounded-sm text-muted-foreground transition-opacity group-hover:opacity-100 hover:bg-destructive/10 hover:text-destructive focus-visible:opacity-100 [@media(hover:hover)]:opacity-0"
								aria-label={`Remove ${item.pattern}`}
								onclick={() => remove(item.index)}
							>
								<RiCloseLine class="size-3.5" />
							</button>
						</div>
					{/each}
				{/if}
			</div>
			<div
				class="flex items-center justify-between gap-2 border-t border-border bg-muted/50 px-3.5 py-2 text-[11px] text-muted-foreground"
			>
				<span>Showing {shown.length} of {patterns.length} patterns</span>
				{#if filter}
					<button
						type="button"
						class="font-medium text-primary hover:underline"
						onclick={() => (filter = '')}
					>
						Clear filter
					</button>
				{/if}
			</div>
		</div>
	{:else}
		<div
			class={cn(
				'flex h-72 overflow-hidden rounded-xl border border-border bg-background transition-colors focus-within:border-primary focus-within:ring-3 focus-within:ring-ring/25 sm:h-[340px]',
				error && 'border-destructive'
			)}
		>
			<div
				class="w-10 shrink-0 overflow-hidden border-r border-border bg-muted/50 py-2.5 pr-2 text-right font-mono text-xs leading-6 text-muted-foreground/70 select-none sm:w-12"
				aria-hidden="true"
			>
				<div style:transform={`translateY(${-rawScrollTop}px)`}>
					{#each lineNumbers as n (n)}
						<div>{n}</div>
					{/each}
				</div>
			</div>
			<textarea
				id="s-ignore-raw"
				class="min-w-0 flex-1 resize-none overflow-auto bg-transparent p-2.5 font-mono text-xs leading-6 whitespace-pre text-foreground outline-none"
				spellcheck={false}
				wrap="off"
				aria-invalid={error ? true : undefined}
				bind:value={text}
				onscroll={(e) => (rawScrollTop = e.currentTarget.scrollTop)}></textarea>
		</div>
	{/if}

	{#if error}
		<p class="text-sm text-destructive" role="alert">{error}</p>
	{/if}
	<p class="text-xs text-muted-foreground">
		One glob pattern per line. Matching files are skipped before the AI sees them.
	</p>
</div>

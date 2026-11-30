<script lang="ts">
	import RiCloseLine from 'remixicon-svelte/icons/close-line';

	let {
		keywords = $bindable(),
		id
	}: {
		keywords: string[];
		id?: string;
	} = $props();

	// The server caps each keyword at 100 characters.
	const MAX_LEN = 100;
	let draft = $state('');
	// Only used imperatively (refocus after removing a chip), so not reactive state.
	let input: HTMLInputElement | undefined;

	function add(raw: string): boolean {
		const value = raw.trim().slice(0, MAX_LEN);
		if (!value) return false;
		if (!keywords.some((k) => k.toLowerCase() === value.toLowerCase())) {
			keywords = [...keywords, value];
		}
		return true;
	}

	function remove(index: number) {
		keywords = keywords.filter((_, i) => i !== index);
		input?.focus();
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Enter' || e.key === ',') {
			e.preventDefault();
			add(draft);
			draft = '';
		} else if (e.key === 'Backspace' && !draft && keywords.length > 0) {
			keywords = keywords.slice(0, -1);
		}
	}

	function onpaste(e: ClipboardEvent) {
		const text = e.clipboardData?.getData('text') ?? '';
		if (!/[\n,]/.test(text)) return;
		e.preventDefault();
		for (const part of text.split(/[\r\n,]+/)) add(part);
	}
</script>

<!-- Clicking the padding focuses the input; keyboard users reach the input directly. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
	class="flex min-h-11 w-full cursor-text flex-wrap items-center gap-1.5 rounded-sm border border-input bg-background px-2 py-1.5 transition-colors focus-within:border-primary focus-within:ring-3 focus-within:ring-ring/25 hover:border-foreground/60"
	onclick={() => input?.focus()}
>
	{#each keywords as keyword, i (keyword)}
		<span
			class="inline-flex max-w-full items-center gap-0.5 rounded-sm border border-border bg-muted py-0.5 pr-0.5 pl-2 text-xs font-medium text-foreground"
		>
			<span class="min-w-0 break-all">{keyword}</span>
			<button
				type="button"
				class="inline-flex size-7 shrink-0 items-center justify-center rounded-sm text-muted-foreground hover:bg-background hover:text-foreground sm:size-5"
				aria-label={`Remove ${keyword}`}
				onclick={(e) => {
					e.stopPropagation();
					remove(i);
				}}
			>
				<RiCloseLine class="size-3" />
			</button>
		</span>
	{/each}
	<input
		bind:this={input}
		{id}
		class="h-7 min-w-32 flex-1 bg-transparent px-1 text-base outline-none placeholder:text-muted-foreground md:text-sm"
		placeholder={keywords.length ? 'Add keyword…' : 'Type a keyword and press Enter…'}
		maxlength={MAX_LEN}
		bind:value={draft}
		{onkeydown}
		{onpaste}
		onblur={() => {
			if (add(draft)) draft = '';
		}}
	/>
</div>

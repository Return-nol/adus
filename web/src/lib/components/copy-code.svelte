<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { cn } from '#lib/utils.js';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';
	import RiFileCopyLine from 'remixicon-svelte/icons/file-copy-line';

	let { code, class: className }: { code: string; class?: string } = $props();

	let copied = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	async function copy() {
		try {
			await navigator.clipboard.writeText(code);
		} catch {
			toast.error('Could not copy to the clipboard');
			return;
		}
		copied = true;
		clearTimeout(timer);
		timer = setTimeout(() => (copied = false), 1600);
	}
</script>

<!-- An inline command with a Copy button, for fix steps the reader runs elsewhere. -->
<span
	data-slot="copy-code"
	class={cn(
		'inline-flex max-w-full items-center gap-1 rounded-md border border-border bg-background py-0.5 pr-0.5 pl-2 align-middle font-mono text-[11.5px] text-foreground',
		className
	)}
>
	<code class="min-w-0 truncate rounded-none bg-transparent p-0 text-[length:inherit]">{code}</code>
	<button
		type="button"
		class="inline-flex shrink-0 items-center gap-1 rounded-sm px-1.5 py-0.5 font-sans text-[10.5px] font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
		aria-label={copied ? 'Copied' : `Copy ${code}`}
		onclick={copy}
	>
		{#if copied}
			<RiCheckLine class="size-3 text-success" /> Copied
		{:else}
			<RiFileCopyLine class="size-3" /> Copy
		{/if}
	</button>
</span>

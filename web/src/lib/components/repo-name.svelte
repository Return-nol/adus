<script lang="ts">
	import { cn } from '#lib/utils.js';

	let { name, class: className }: { name: string; class?: string } = $props();

	// Styling only: the namespace before the last `/` of the server's `display_name` is muted.
	// Nothing is rebuilt from parts, so the shown text is always the server value.
	const cut = $derived(name.lastIndexOf('/') + 1);
	const ns = $derived(name.slice(0, cut));
	const base = $derived(name.slice(cut));
</script>

<!-- Keep the two inner spans on one line: whitespace between them would show as a gap. -->
<span class={cn('min-w-0 truncate font-mono text-[12.5px]', className)} title={name}>
	<span class="text-muted-foreground">{ns}</span><span class="font-medium">{base}</span>
</span>

<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';

	let {
		dirty,
		busy,
		onDiscard,
		form,
		saveLabel = 'Save changes'
	}: {
		/** Something differs from the saved values: enables Discard and Save. */
		dirty: boolean;
		busy: boolean;
		onDiscard: () => void;
		/** The form id, when the bar is rendered outside its `<form>`. */
		form?: string;
		saveLabel?: string;
	} = $props();
</script>

<!-- A form's only Save: sticky at the viewport bottom while scrolling, resting after the last
section at the end. Render it as the form's last child (or pass `form`). -->
<div class="sticky bottom-[max(1rem,env(safe-area-inset-bottom))] z-30 min-w-0">
	<div
		class={cn(
			'flex items-center justify-between gap-3 rounded-xl border bg-card/75 px-4 py-3 shadow-lg backdrop-blur-md transition-colors',
			dirty ? 'border-primary/40' : 'border-border'
		)}
	>
		<div class="flex min-w-0 items-center gap-2.5" aria-live="polite">
			{#if dirty}
				<span class="size-2 shrink-0 animate-pulse rounded-full bg-primary"></span>
				<span class="truncate text-sm font-medium text-foreground sm:hidden">Unsaved changes</span>
				<span class="hidden truncate text-sm font-medium text-foreground sm:inline">
					You have unsaved changes
				</span>
			{:else}
				<RiCheckLine class="size-4 shrink-0 text-muted-foreground" />
				<span class="truncate text-sm text-muted-foreground sm:hidden">Saved</span>
				<span class="hidden truncate text-sm text-muted-foreground sm:inline">
					All changes saved
				</span>
			{/if}
		</div>
		<div class="flex shrink-0 items-center gap-2">
			<Button type="button" variant="ghost" size="sm" disabled={busy || !dirty} onclick={onDiscard}>
				Discard
			</Button>
			<Button type="submit" size="sm" {form} disabled={busy || !dirty}>{saveLabel}</Button>
		</div>
	</div>
</div>

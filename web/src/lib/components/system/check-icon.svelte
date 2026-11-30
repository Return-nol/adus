<script lang="ts">
	import { cn } from '#lib/utils.js';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';
	import RiCloseLine from 'remixicon-svelte/icons/close-line';
	import RiErrorWarningLine from 'remixicon-svelte/icons/error-warning-line';
	import RiLoader4Line from 'remixicon-svelte/icons/loader-4-line';
	import type { CheckStatus } from './check.js';

	let { status, busy = false }: { status: CheckStatus; busy?: boolean } = $props();

	const label = { ok: 'OK', warn: 'Warning', fail: 'Failed' };
</script>

{#if busy}
	<RiLoader4Line class="size-4 shrink-0 animate-spin text-muted-foreground" aria-label="Checking" />
{:else}
	<span
		class={cn(
			'inline-flex size-5 shrink-0 items-center justify-center rounded-full',
			status === 'ok' && 'bg-success/12 text-success dark:bg-success/15',
			status === 'warn' && 'bg-warning/12 text-warning dark:bg-warning/15',
			status === 'fail' && 'bg-destructive/10 text-destructive dark:bg-destructive/15'
		)}
		role="img"
		aria-label={label[status]}
	>
		{#if status === 'ok'}
			<RiCheckLine class="size-3.5" />
		{:else if status === 'warn'}
			<RiErrorWarningLine class="size-3.5" />
		{:else}
			<RiCloseLine class="size-3.5" />
		{/if}
	</span>
{/if}

<script lang="ts">
	import CopyCode from '#lib/components/copy-code.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { cn } from '#lib/utils.js';
	import RiArrowRightLine from 'remixicon-svelte/icons/arrow-right-line';
	import CheckIcon from './check-icon.svelte';
	import { fixLink, fixParts, splitName, type Check } from './check.js';

	let { check, busy = false }: { check: Check; busy?: boolean } = $props();

	const name = $derived(splitName(check));
	const link = $derived(check.fix ? fixLink(check.fix) : null);
	// Default provider reads `name (primary / fast)`: show the models as chips.
	const provider = $derived.by(() => {
		if (name.label !== 'Default provider' || !name.detail) return null;
		const m = /^(.*) \((.*)\)$/.exec(name.detail);
		return m ? { name: m[1], models: m[2].split(' / ') } : null;
	});
</script>

{#if check.status === 'ok'}
	<div
		class="flex flex-col gap-2 px-(--card-spacing) py-3.5 sm:flex-row sm:items-center sm:justify-between"
	>
		<span class="text-[13.5px] font-medium text-foreground">{name.label}</span>
		<span class="flex min-w-0 flex-wrap items-center gap-2 sm:justify-end">
			{#if busy}
				<span class="text-xs text-muted-foreground">Checking…</span>
			{:else if provider}
				<span class="text-[13px] font-medium">{provider.name}</span>
				{#each provider.models as model, i (i)}
					<code class={cn('text-[11px]', i > 0 && 'text-muted-foreground')}>{model}</code>
				{/each}
			{:else if name.label === 'Git' && name.detail}
				<code class="text-xs">{name.detail}</code>
			{:else if name.detail}
				<span class="min-w-0 truncate text-[13px] font-medium" title={name.detail}>
					{name.detail}
				</span>
			{/if}
			<CheckIcon status="ok" {busy} />
		</span>
	</div>
{:else}
	<!-- A problem: what it breaks and how to fix it. -->
	<div
		class={cn(
			'space-y-3 px-(--card-spacing) py-4',
			check.status === 'warn' ? 'bg-warning/5 dark:bg-warning/8' : 'bg-destructive/5'
		)}
	>
		<div class="flex items-start gap-2.5">
			<span class="mt-0.5"><CheckIcon status={check.status} {busy} /></span>
			<p class="flex min-w-0 flex-wrap items-center gap-2">
				<span class="text-[13.5px] font-semibold text-foreground">{name.label}</span>
				{#if name.detail}
					<span class="min-w-0 truncate font-mono text-xs text-muted-foreground">
						{name.detail}
					</span>
				{/if}
				<StatusPill tone={check.status === 'warn' ? 'warning' : 'danger'}>
					{check.status === 'warn' ? 'Action needed' : 'Failed'}
				</StatusPill>
			</p>
		</div>
		<div class="space-y-2 pl-7.5 text-[12.5px] leading-relaxed text-muted-foreground">
			{#if check.impact}
				<p><span class="font-medium text-foreground">Impact:</span> {check.impact}</p>
			{/if}
			{#if check.fix}
				<p>
					<span class="font-medium text-foreground">Fix:</span>
					{#each fixParts(check.fix) as part, i (i)}
						{#if part.code}<CopyCode code={part.text} />{:else}{part.text}{/if}
					{/each}
				</p>
			{/if}
			{#if link}
				<a
					href={link.href}
					class="inline-flex items-center gap-1 text-xs font-semibold text-primary hover:underline"
				>
					Go to {link.label}
					<RiArrowRightLine class="size-3.5" />
				</a>
			{/if}
		</div>
	</div>
{/if}

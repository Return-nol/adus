<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';

	let {
		id,
		label,
		value = $bindable(),
		min,
		max,
		unit,
		error,
		help
	}: {
		id: string;
		label: string;
		value: number | null;
		min: number;
		max: number;
		/** Muted suffix inside the field ("files", "tokens"…). */
		unit?: string;
		error?: string;
		help?: Snippet;
	} = $props();

	const fmt = (n: number) => n.toLocaleString('en-US');
	const describedBy = $derived(
		[error && `${id}-error`, help && `${id}-help`].filter(Boolean).join(' ') || undefined
	);
</script>

<div class="grid min-w-0 content-start gap-2">
	<div class="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5">
		<Label for={id}>{label}</Label>
		<span class="font-mono text-[11px] text-muted-foreground">{fmt(min)}–{fmt(max)}</span>
	</div>
	<div class="relative">
		<Input
			{id}
			type="number"
			inputmode="numeric"
			step="1"
			{min}
			{max}
			class="font-mono"
			style={unit ? `padding-right: calc(${unit.length}ch + 1.25rem)` : undefined}
			aria-invalid={error ? true : undefined}
			aria-describedby={describedBy}
			bind:value
		/>
		{#if unit}
			<span
				class="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-xs text-muted-foreground"
			>
				{unit}
			</span>
		{/if}
	</div>
	{#if error}
		<p id={`${id}-error`} class="text-xs text-destructive" role="alert">{error}</p>
	{/if}
	{#if help}
		<p id={`${id}-help`} class="text-xs leading-relaxed text-muted-foreground">
			{@render help()}
		</p>
	{/if}
</div>

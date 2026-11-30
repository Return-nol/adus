<script lang="ts">
	import { Input } from '#lib/components/ui/input/index.js';
	import { cn } from '#lib/utils.js';
	import RiCloseLine from 'remixicon-svelte/icons/close-line';
	import RiSearchLine from 'remixicon-svelte/icons/search-line';
	import type { HTMLInputAttributes } from 'svelte/elements';

	let {
		ref = $bindable(null),
		value = $bindable(''),
		class: className,
		...restProps
	}: Omit<HTMLInputAttributes, 'type' | 'value' | 'files' | 'children'> & {
		ref?: HTMLInputElement | null;
		value?: string;
		/** Every search box needs an accessible name. */
		'aria-label': string;
	} = $props();
</script>

<!-- A filter box: search icon, the input, and a clear button once something is typed. -->
<div data-slot="search-input" class={cn('relative min-w-0', className)}>
	<RiSearchLine
		class="pointer-events-none absolute top-1/2 left-3 size-3.5 -translate-y-1/2 text-muted-foreground"
	/>
	<Input bind:ref bind:value class="pr-9 pl-8" {...restProps} />
	{#if value}
		<button
			type="button"
			class="absolute top-1/2 right-1 inline-flex size-7 -translate-y-1/2 items-center justify-center rounded-sm text-muted-foreground hover:text-foreground"
			aria-label="Clear filter"
			onclick={() => {
				value = '';
				ref?.focus();
			}}
		>
			<RiCloseLine class="size-3.5" />
		</button>
	{/if}
</div>

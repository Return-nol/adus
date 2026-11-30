<script lang="ts">
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import RiEyeLine from 'remixicon-svelte/icons/eye-line';
	import RiEyeOffLine from 'remixicon-svelte/icons/eye-off-line';

	// A password input with a show / hide toggle and an optional error line under it.
	let {
		id,
		label,
		value = $bindable(''),
		autocomplete,
		placeholder,
		error = ''
	}: {
		id: string;
		label: string;
		value?: string;
		autocomplete: 'current-password' | 'new-password';
		placeholder?: string;
		error?: string;
	} = $props();

	let visible = $state(false);
</script>

<div class="grid gap-1.5">
	<Label for={id}>{label}</Label>
	<InputGroup.Root>
		<InputGroup.Input
			{id}
			type={visible ? 'text' : 'password'}
			{autocomplete}
			{placeholder}
			aria-invalid={error ? true : undefined}
			aria-describedby={error ? `${id}-error` : undefined}
			bind:value
		/>
		<InputGroup.Addon align="inline-end">
			<InputGroup.Button
				size="icon-xs"
				aria-label={visible ? `Hide ${label.toLowerCase()}` : `Show ${label.toLowerCase()}`}
				aria-pressed={visible}
				onclick={() => (visible = !visible)}
			>
				{#if visible}<RiEyeOffLine />{:else}<RiEyeLine />{/if}
			</InputGroup.Button>
		</InputGroup.Addon>
	</InputGroup.Root>
	{#if error}<p id={`${id}-error`} role="alert" class="text-xs text-destructive">{error}</p>{/if}
</div>

<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';
	import FormCard from './form-card.svelte';
	import PasswordField from './password-field.svelte';

	const MIN_LENGTH = 8;

	let current = $state('');
	let next = $state('');
	let confirm = $state('');
	let busy = $state(false);
	let currentError = $state('');
	let formError = $state('');

	const checks = $derived([
		{ label: `At least ${MIN_LENGTH} characters`, met: next.length >= MIN_LENGTH },
		{ label: 'Passwords match', met: next.length > 0 && next === confirm }
	]);
	const ready = $derived(current.length > 0 && checks.every((c) => c.met));

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!ready || busy) return;
		busy = true;
		currentError = '';
		formError = '';
		try {
			await api<void>('PUT', '/me/password', { current_password: current, new_password: next });
			current = next = confirm = '';
			toast.success('Password changed. Your other sessions were signed out.');
		} catch (e) {
			if (e instanceof ApiError && e.code === 'invalid_current_password')
				currentError = 'The current password is incorrect.';
			else if (e instanceof ApiError && e.code === 'validation_error') formError = e.message;
			else toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
		} finally {
			busy = false;
		}
	}
</script>

<FormCard onsubmit={submit} aria-label="Change password">
	<PasswordField
		id="current-password"
		label="Current password"
		autocomplete="current-password"
		error={currentError}
		bind:value={current}
	/>
	<div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
		<PasswordField
			id="new-password"
			label="New password"
			autocomplete="new-password"
			placeholder={`Min. ${MIN_LENGTH} characters`}
			bind:value={next}
		/>
		<PasswordField
			id="confirm-password"
			label="Confirm new password"
			autocomplete="new-password"
			placeholder="Repeat new password"
			bind:value={confirm}
		/>
	</div>
	<ul class="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-xs" aria-label="Requirements">
		{#each checks as c (c.label)}
			<li
				class={cn(
					'inline-flex items-center gap-1.5 transition-colors',
					c.met ? 'text-success' : 'text-muted-foreground'
				)}
			>
				{#if c.met}
					<RiCheckLine class="size-3.5" aria-hidden="true" />
				{:else}
					<span class="mx-1 size-1.5 rounded-full bg-current" aria-hidden="true"></span>
				{/if}
				{c.label}
				<span class="sr-only">{c.met ? '(met)' : '(not met)'}</span>
			</li>
		{/each}
	</ul>
	{#if formError}<p role="alert" class="text-xs text-destructive">{formError}</p>{/if}

	{#snippet footer()}
		<span class="text-xs text-muted-foreground">Signs you out on every other device.</span>
		<Button type="submit" size="sm" disabled={!ready || busy}>
			{busy ? 'Changing…' : 'Change password'}
		</Button>
	{/snippet}
</FormCard>

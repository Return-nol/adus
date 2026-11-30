<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api, ApiError } from '#lib/api.js';
	import { HOME_PATH, setUser, type User } from '#lib/session.svelte.js';
	import AuthShell from '#lib/components/auth-shell.svelte';
	import PasswordChecks from '#lib/components/password-checks.svelte';
	import PasswordField from '#lib/components/password-field.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import RiArrowRightLine from 'remixicon-svelte/icons/arrow-right-line';
	import RiLoader3Line from 'remixicon-svelte/icons/loader-3-line';

	const MIN_LENGTH = 8;

	let email = $state('');
	let password = $state('');
	let confirm = $state('');
	let error = $state('');
	let busy = $state(false);

	const checks = $derived([
		{ label: `At least ${MIN_LENGTH} characters`, met: password.length >= MIN_LENGTH },
		{ label: 'Passwords match', met: password.length > 0 && password === confirm }
	]);
	const ready = $derived(checks.every((c) => c.met));

	// Setup only exists until the first admin is created.
	onMount(async () => {
		try {
			const status = await api<{ needs_setup: boolean }>('GET', '/auth/status');
			if (!status.needs_setup) await goto('/login', { replace: true });
		} catch {
			// Server unreachable: the form's own error message covers it on submit.
		}
	});

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!ready || busy) return;
		busy = true;
		error = '';
		try {
			// Setup also starts a session, so the new admin is logged in.
			setUser(await api<User>('POST', '/auth/setup', { email, password }));
			await goto(HOME_PATH, { replace: true });
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not reach the server';
		} finally {
			busy = false;
		}
	}
</script>

<AuthShell
	title="Welcome to Adus"
	description="Create the first admin account to start reviewing pull requests."
>
	<form class="grid gap-4" onsubmit={submit}>
		<div class="grid gap-1.5">
			<Label for="email">Email</Label>
			<Input
				id="email"
				name="email"
				type="email"
				autocomplete="username"
				placeholder="you@example.com"
				required
				bind:value={email}
			/>
		</div>
		<PasswordField
			id="password"
			name="password"
			label="Password"
			autocomplete="new-password"
			placeholder={`Min. ${MIN_LENGTH} characters`}
			required
			bind:value={password}
		/>
		<PasswordField
			id="confirm-password"
			label="Confirm password"
			autocomplete="new-password"
			placeholder="Repeat password"
			required
			bind:value={confirm}
		/>
		<PasswordChecks {checks} />
		{#if error}<p class="text-sm text-destructive" role="alert">{error}</p>{/if}
		<Button type="submit" class="mt-1.5 w-full" disabled={!ready || busy}>
			{#if busy}
				<RiLoader3Line class="animate-spin" aria-hidden="true" />
				Creating admin…
			{:else}
				Create admin
				<RiArrowRightLine aria-hidden="true" />
			{/if}
		</Button>
	</form>

	{#snippet note()}
		This page closes once the first admin exists. Add more users from the Users page.
	{/snippet}
</AuthShell>

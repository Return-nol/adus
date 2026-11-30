<script lang="ts">
	import { goto } from '$app/navigation';
	import { api, ApiError } from '#lib/api.js';
	import { HOME_PATH, setUser, type User } from '#lib/session.svelte.js';
	import AuthShell from '#lib/components/auth-shell.svelte';
	import PasswordField from '#lib/components/password-field.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import RiArrowRightLine from 'remixicon-svelte/icons/arrow-right-line';
	import RiLoader3Line from 'remixicon-svelte/icons/loader-3-line';

	let email = $state('');
	let password = $state('');
	let error = $state('');
	let busy = $state(false);

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		busy = true;
		error = '';
		try {
			setUser(await api<User>('POST', '/auth/login', { email, password }));
			await goto(HOME_PATH, { replace: true });
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not reach the server';
		} finally {
			busy = false;
		}
	}
</script>

<AuthShell
	title="Sign in to Adus"
	description="Manage repositories, review rules, and pull request activity."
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
			autocomplete="current-password"
			required
			bind:value={password}
		/>
		{#if error}<p class="text-sm text-destructive" role="alert">{error}</p>{/if}
		<Button type="submit" class="mt-1.5 w-full" disabled={busy}>
			{#if busy}
				<RiLoader3Line class="animate-spin" aria-hidden="true" />
				Signing in…
			{:else}
				Sign in
				<RiArrowRightLine aria-hidden="true" />
			{/if}
		</Button>
	</form>

	{#snippet note()}
		Forgot your password? Ask an admin to reset it.
	{/snippet}
</AuthShell>

<script lang="ts">
	import { onDestroy } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { session, type User } from '#lib/session.svelte.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as InputGroup from '#lib/components/ui/input-group/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import FormCard from './form-card.svelte';

	const saved = $derived(session.user?.github_login ?? '');
	// Starts from the saved login; Save writes it back to the session.
	let login = $state(session.user?.github_login ?? '');
	let busy = $state(false);
	let error = $state('');
	// The login whose GitHub avatar failed to load; the initials show instead.
	let avatarFailed = $state('');

	/** What gets saved: trimmed, without a leading `@`. */
	const tidy = (value: string) => value.trim().replace(/^@+/, '');
	const clean = $derived(tidy(login));
	const dirty = $derived(clean !== saved);

	// The avatar preview follows the input only after typing pauses, so github.com is not asked
	// for an image on every keystroke.
	const PREVIEW_DELAY_MS = 400;
	let preview = $state(tidy(session.user?.github_login ?? ''));
	let previewTimer: ReturnType<typeof setTimeout> | undefined;

	function setLogin(value: string) {
		login = value;
		clearTimeout(previewTimer);
		previewTimer = setTimeout(() => (preview = tidy(value)), PREVIEW_DELAY_MS);
	}

	onDestroy(() => clearTimeout(previewTimer));

	async function submit(event: SubmitEvent) {
		event.preventDefault();
		if (!dirty || busy) return;
		busy = true;
		error = '';
		try {
			const user = await api<User>('PUT', '/me', { github_login: clean });
			session.user = user;
			login = user.github_login ?? '';
			clearTimeout(previewTimer);
			preview = tidy(login);
			toast.success(user.github_login ? `Linked as @${user.github_login}` : 'GitHub login cleared');
		} catch (e) {
			if (e instanceof ApiError && e.code === 'github_login_taken')
				error = 'Another user has already linked this GitHub login.';
			else toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
		} finally {
			busy = false;
		}
	}
</script>

<FormCard onsubmit={submit} aria-label="GitHub login">
	<div class="grid gap-1.5">
		<div class="flex min-h-5 items-center justify-between gap-3">
			<Label for="github-login">GitHub username</Label>
			{#if preview}
				<!-- Preview of the account the commands will be matched to (debounced). -->
				<span class="inline-flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
					{#if avatarFailed === preview}
						<span
							class="inline-flex size-5 shrink-0 items-center justify-center rounded-full bg-primary/12 text-[9px] font-semibold text-primary uppercase"
							aria-hidden="true"
						>
							{preview.slice(0, 2)}
						</span>
					{:else}
						<img
							src={`https://github.com/${encodeURIComponent(preview)}.png?size=64`}
							alt=""
							referrerpolicy="no-referrer"
							class="size-5 shrink-0 rounded-full border border-border object-cover"
							onerror={() => (avatarFailed = preview)}
						/>
					{/if}
					<span class="truncate font-mono text-[11.5px] text-foreground">@{preview}</span>
				</span>
			{/if}
		</div>
		<InputGroup.Root>
			<InputGroup.Addon class="font-mono text-muted-foreground">@</InputGroup.Addon>
			<InputGroup.Input
				id="github-login"
				placeholder="octocat"
				autocomplete="off"
				spellcheck={false}
				aria-invalid={error ? true : undefined}
				aria-describedby={error ? 'github-login-error' : undefined}
				bind:value={() => login, setLogin}
			/>
		</InputGroup.Root>
		{#if error}
			<p id="github-login-error" role="alert" class="text-xs text-destructive">{error}</p>
		{/if}
	</div>

	{#snippet footer()}
		<span class="inline-flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground">
			{#if dirty}
				<span class="size-1.5 shrink-0 animate-pulse rounded-full bg-primary" aria-hidden="true"
				></span>
				Unsaved changes
			{:else if saved}
				<span class="truncate">Linked as <span class="font-mono">@{saved}</span></span>
			{:else}
				Not linked
			{/if}
		</span>
		<Button type="submit" size="sm" disabled={!dirty || busy}>
			{busy ? 'Saving…' : clean || !saved ? 'Save' : 'Unlink'}
		</Button>
	{/snippet}
</FormCard>

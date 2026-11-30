<script lang="ts">
	import { session } from '#lib/session.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import GithubForm from '#lib/components/profile/github-form.svelte';
	import PasswordForm from '#lib/components/profile/password-form.svelte';
	import SplitRow from '#lib/components/profile/split-row.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import UserAvatar from '#lib/components/user-avatar.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';

	const user = $derived(session.user);
</script>

<Page.Root>
	<!-- Identity: who is signed in, their role, and whether review commands can find them. -->
	<Page.Header divider>
		<div class="flex min-w-0 items-center gap-3.5">
			<span
				class="relative inline-flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-full border border-primary/25 bg-primary/12 text-base font-semibold text-primary"
				aria-hidden="true"
			>
				<UserAvatar email={user?.email ?? ''} size={44} />
			</span>
			<div class="min-w-0">
				<div class="flex flex-wrap items-center gap-2.5">
					<Page.Title>Profile</Page.Title>
					{#if user?.role === 'admin'}
						<Badge variant="outline" class="border-primary/30 bg-primary/10 text-primary">
							Admin
						</Badge>
					{:else if user}
						<Badge variant="secondary">User</Badge>
					{/if}
				</div>
				<Page.Description class="truncate">{user?.email}</Page.Description>
			</div>
		</div>
		<Page.Actions>
			{#if user?.github_login}
				<StatusPill tone="success" class="h-7 px-3 text-xs">
					GitHub: <span class="font-mono">@{user.github_login}</span>
				</StatusPill>
			{:else}
				<StatusPill class="h-7 px-3 text-xs">GitHub: Not linked</StatusPill>
			{/if}
		</Page.Actions>
	</Page.Header>

	<SplitRow title="GitHub identity">
		{#snippet description()}
			<p>
				Used to match your <code>@adudu</code> commands on GitHub pull requests. Leave empty to clear
				it.
			</p>
			<div class="flex flex-wrap gap-1.5 pt-2.5" aria-label="Example commands">
				{#each ['@adudu review', '@adudu remember: …'] as cmd (cmd)}
					<code class="border border-border font-mono text-[11px]">{cmd}</code>
				{/each}
			</div>
		{/snippet}
		<GithubForm />
	</SplitRow>

	<SplitRow title="Password">
		{#snippet description()}
			<p>
				Update the password you sign in with. Use at least 8 characters; changing it signs you out
				of every other session.
			</p>
		{/snippet}
		<PasswordForm />
	</SplitRow>
</Page.Root>

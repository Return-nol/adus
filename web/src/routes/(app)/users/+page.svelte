<script lang="ts">
	import { api, reload } from '#lib/api.js';
	import { Busy } from '#lib/busy.svelte.js';
	import { session, type User } from '#lib/session.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import ResetPasswordDialog from '#lib/components/reset-password-dialog.svelte';
	import * as Rows from '#lib/components/rows/index.js';
	import SearchInput from '#lib/components/search-input.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import UserFormDialog from '#lib/components/user-form-dialog.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { cn } from '#lib/utils.js';
	import RiAddLine from 'remixicon-svelte/icons/add-line';
	import RiKey2Line from 'remixicon-svelte/icons/key-2-line';
	import RiPencilLine from 'remixicon-svelte/icons/pencil-line';
	import type { PageProps } from './$types';

	/** User, role, GitHub login, added, active, actions. */
	const columns = 'minmax(0,1fr) 6.5rem 10rem 8rem 7rem 5.5rem';
	const headers = ['User', 'Role', 'GitHub login', 'Added', 'Active', ''];
	const added = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });

	let { data }: PageProps = $props();
	const users = $derived(data.users);
	const busy = new Busy();
	let formOpen = $state(false);
	let resetOpen = $state(false);
	let selected = $state.raw<User | null>(null);
	let query = $state('');
	let roleFilter = $state<'all' | 'admin' | 'user'>('all');

	const q = $derived(query.trim().toLowerCase());
	const adminCount = $derived(users.filter((u) => u.role === 'admin').length);
	const shown = $derived(
		users.filter(
			(u) =>
				(roleFilter === 'all' || u.role === roleFilter) &&
				(u.email.toLowerCase().includes(q) || !!u.github_login?.toLowerCase().includes(q))
		)
	);

	function openForm(user: User | null) {
		selected = user;
		formOpen = true;
	}

	function openReset(user: User) {
		selected = user;
		resetOpen = true;
	}

	// e.g. 409 last_admin is toasted; the switch snaps back because it reads `user.disabled`.
	function setActive(user: User, active: boolean) {
		busy.run(user.id, () => api('PATCH', `/users/${user.id}`, { disabled: !active }));
	}
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>Users</Page.Title>
		<Page.Description>
			Manage who can sign in to Adus, their roles, and the GitHub accounts linked for review
			commands.
		</Page.Description>
		<Page.Actions>
			<Button onclick={() => openForm(null)}><RiAddLine /> Add user</Button>
		</Page.Actions>
	</Page.Header>

	<Section.Root>
		<Section.Title class="sr-only">All users</Section.Title>
		<Section.Toolbar class="flex flex-col gap-2.5 sm:flex-row sm:items-center sm:justify-between">
			<SearchInput
				bind:value={query}
				class="sm:w-64"
				placeholder="Search email or GitHub login…"
				aria-label="Search users"
			/>
			<div class="flex flex-wrap items-center justify-between gap-2.5">
				<SegmentedControl
					bind:value={roleFilter}
					aria-label="Filter by role"
					options={[
						{ value: 'all', label: 'All', count: users.length },
						{ value: 'admin', label: 'Admins', count: adminCount },
						{ value: 'user', label: 'Users', count: users.length - adminCount }
					]}
				/>
				<span class="text-xs whitespace-nowrap text-muted-foreground" aria-live="polite">
					Showing {shown.length} of {users.length}
				</span>
			</div>
		</Section.Toolbar>

		<Section.Content flush>
			<Rows.Root {columns} aria-label="Users">
				<Rows.Header>
					{#each headers as h, i (i)}
						<Rows.Head class={cn(!h && 'text-right')}>{h || 'Actions'}</Rows.Head>
					{/each}
				</Rows.Header>
				{#each shown as user (user.id)}
					{@const isMe = user.id === session.user?.id}
					<Rows.Row inactive={user.disabled}>
						<Rows.Cell variant="primary">
							<span class="flex min-w-0 items-center gap-2">
								<span class="truncate text-[13px] font-medium" title={user.email}>
									{user.email}
								</span>
								{#if isMe}<Badge variant="secondary" class="shrink-0">You</Badge>{/if}
							</span>
						</Rows.Cell>
						<Rows.Cell label="Role">
							{#if user.role === 'admin'}
								<Badge variant="outline" class="border-primary/30 bg-primary/10 text-primary">
									Admin
								</Badge>
							{:else}
								<Badge variant="secondary">User</Badge>
							{/if}
						</Rows.Cell>
						<Rows.Cell label="GitHub login">
							{#if user.github_login}
								<span class="truncate font-mono text-xs" title={user.github_login}>
									@{user.github_login}
								</span>
							{:else}
								<span class="text-xs text-muted-foreground">Not linked</span>
							{/if}
						</Rows.Cell>
						<Rows.Cell label="Added">
							<time class="text-xs text-muted-foreground" datetime={user.created_at}>
								{added.format(new Date(user.created_at))}
							</time>
						</Rows.Cell>
						<Rows.Cell label="Active">
							<span class="flex items-center gap-2">
								<!-- You can't disable yourself; the server also refuses the last admin. -->
								<Switch
									aria-label={`Active: ${user.email}`}
									disabled={isMe}
									bind:checked={() => !user.disabled, (active) => setActive(user, active)}
								/>
								<span class="text-xs text-muted-foreground">
									{user.disabled ? 'Disabled' : 'Active'}
								</span>
							</span>
						</Rows.Cell>
						<Rows.Cell variant="actions">
							<Button
								variant="ghost"
								size="icon-sm"
								class="text-muted-foreground"
								aria-label={`Edit ${user.email}`}
								title="Edit user"
								onclick={() => openForm(user)}
							>
								<RiPencilLine />
							</Button>
							<Button
								variant="ghost"
								size="icon-sm"
								class="text-muted-foreground"
								aria-label={`Reset password for ${user.email}`}
								title="Reset password"
								onclick={() => openReset(user)}
							>
								<RiKey2Line />
							</Button>
						</Rows.Cell>
					</Rows.Row>
				{:else}
					<Rows.Empty>No users match the current filter.</Rows.Empty>
				{/each}
			</Rows.Root>
		</Section.Content>
	</Section.Root>
</Page.Root>

<UserFormDialog bind:open={formOpen} user={selected} onsaved={reload} />
<ResetPasswordDialog bind:open={resetOpen} user={selected} />

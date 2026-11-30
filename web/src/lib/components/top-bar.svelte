<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import BrandMark from '#lib/components/brand-mark.svelte';
	import { navPillClass } from '#lib/components/page/pill.js';
	import UserAvatar from '#lib/components/user-avatar.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import ThemeToggle from '#lib/components/theme-toggle.svelte';
	import { Button } from '#lib/components/ui/button/index.js';
	import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { health, loadHealth, verdictPill } from '#lib/health.svelte.js';
	import { HOME_PATH, logout, session } from '#lib/session.svelte.js';
	import { cn } from '#lib/utils.js';
	import RiArrowDownSLine from 'remixicon-svelte/icons/arrow-down-s-line';
	import RiBarChartLine from 'remixicon-svelte/icons/bar-chart-line';
	import RiGitPullRequestLine from 'remixicon-svelte/icons/git-pull-request-line';
	import RiGitRepositoryLine from 'remixicon-svelte/icons/git-repository-line';
	import RiGroupLine from 'remixicon-svelte/icons/group-line';
	import RiLogoutBoxRLine from 'remixicon-svelte/icons/logout-box-r-line';
	import RiMenuLine from 'remixicon-svelte/icons/menu-line';
	import RiPlugLine from 'remixicon-svelte/icons/plug-line';
	import RiPulseLine from 'remixicon-svelte/icons/pulse-line';
	import RiRobot2Line from 'remixicon-svelte/icons/robot-2-line';
	import RiRulerLine from 'remixicon-svelte/icons/ruler-line';
	import RiSettings3Line from 'remixicon-svelte/icons/settings-3-line';
	import RiShieldUserLine from 'remixicon-svelte/icons/shield-user-line';
	import RiUserLine from 'remixicon-svelte/icons/user-line';

	// Icons show in the mobile sheet and the Admin Panel menu; the desktop bar keeps text-only pills.
	type Link = { label: string; href: string; icon: typeof RiUserLine };

	const coreLinks: Link[] = [
		{ label: 'Reviews', href: '/reviews', icon: RiGitPullRequestLine },
		{ label: 'Repositories', href: '/repositories', icon: RiGitRepositoryLine },
		{ label: 'Review Rules', href: '/rules', icon: RiRulerLine },
		{ label: 'AI Providers', href: '/ai-providers', icon: RiRobot2Line },
		{ label: 'Token Usage', href: '/usage', icon: RiBarChartLine }
	];
	const adminLinks: (Link & { description: string })[] = [
		{
			label: 'Settings',
			href: '/settings',
			description: 'Review engine, budgets & exclusions',
			icon: RiSettings3Line
		},
		{
			label: 'Plugins',
			href: '/plugins',
			description: 'Optional add-ons for review agents',
			icon: RiPlugLine
		},
		{ label: 'Users', href: '/users', description: 'Access & roles', icon: RiGroupLine },
		{
			label: 'System status',
			href: '/system',
			description: 'Infrastructure & webhooks',
			icon: RiPulseLine
		}
	];
	const profileLink: Link = { label: 'Profile', href: '/profile', icon: RiUserLine };

	// Refresh the health pill this often while the tab is visible (the server serves a cached report).
	const HEALTH_POLL_MS = 5 * 60 * 1000;

	const isAdmin = $derived(session.user?.role === 'admin');
	const email = $derived(session.user?.email ?? '');
	const adminActive = $derived(adminLinks.some((l) => isActive(l.href)));
	const pill = $derived(health.verdict ? verdictPill[health.verdict] : null);

	let sheetOpen = $state(false);

	function isActive(href: string): boolean {
		return page.url.pathname.startsWith(href);
	}

	const headerClass =
		'sticky top-0 z-30 h-topbar border-b border-border/80 bg-background/90 backdrop-blur-md';
	const rowClass = 'mx-auto flex h-full max-w-6xl items-center gap-3 px-5 sm:px-8';
	const avatarClass =
		'relative inline-flex size-8 shrink-0 items-center overflow-hidden justify-center rounded-full border border-border bg-muted text-xs font-semibold text-foreground transition-colors outline-none hover:border-primary/60 focus-visible:ring-[3px] focus-visible:ring-ring/50';
	// ThemeToggle sizes its own buttons at text-xs; the top bar keeps every label at text-sm or larger.
	const themeClass = '[&_[role=radio]]:text-sm';
	const healthLinkClass =
		'rounded-full outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50';

	// A failed poll keeps the last verdict; the System status page reports the error itself.
	const pollHealth = () => loadHealth().catch(() => {});

	onMount(() => {
		if (!isAdmin) return;
		pollHealth();
		const timer = setInterval(() => {
			if (!document.hidden) pollHealth();
		}, HEALTH_POLL_MS);
		return () => clearInterval(timer);
	});
</script>

<header class={headerClass}>
	<div class={rowClass}>
		<a href={HOME_PATH} class="flex shrink-0 items-center gap-2.5">
			<BrandMark />
			<span class="font-display text-[15px] font-semibold tracking-tight">Adus</span>
		</a>
		<div class="hidden h-5 w-px shrink-0 bg-border lg:block" aria-hidden="true"></div>
		<nav aria-label="Primary" class="hidden items-center gap-1 lg:flex">
			{#each coreLinks as link (link.href)}
				<a
					href={link.href}
					aria-current={isActive(link.href) ? 'page' : undefined}
					class={cn(navPillClass(isActive(link.href)), 'text-sm')}
				>
					{link.label}
				</a>
			{/each}
		</nav>

		<div class="ml-auto flex shrink-0 items-center gap-2">
			{#if isAdmin}
				<a
					href="/system"
					title="System status"
					aria-current={isActive('/system') ? 'page' : undefined}
					class={healthLinkClass}
				>
					<StatusPill
						tone={pill?.tone ?? 'neutral'}
						class={cn('h-7 text-xs', isActive('/system') && 'ring-2 ring-border')}
					>
						{pill?.label ?? 'Checking…'}
					</StatusPill>
				</a>

				<div class="hidden lg:block">
					<DropdownMenu.Root>
						<DropdownMenu.Trigger>
							{#snippet child({ props })}
								<Button
									{...props}
									variant="ghost"
									size="sm"
									class={cn(
										adminActive ? 'font-semibold text-foreground' : 'text-muted-foreground'
									)}
								>
									<RiShieldUserLine />
									<span>Admin Panel</span>
									<RiArrowDownSLine class="opacity-70" />
								</Button>
							{/snippet}
						</DropdownMenu.Trigger>
						<DropdownMenu.Content align="end" class="w-72">
							<DropdownMenu.Label class="text-sm">Administration</DropdownMenu.Label>
							{#each adminLinks as link (link.href)}
								<DropdownMenu.Item
									class={cn('items-start py-2', isActive(link.href) && 'bg-muted')}
								>
									{#snippet child({ props })}
										<a
											href={link.href}
											aria-current={isActive(link.href) ? 'page' : undefined}
											{...props}
										>
											<link.icon class="mt-0.5 text-muted-foreground" />
											<span class="grid gap-0.5">
												<span class="text-sm font-semibold">{link.label}</span>
												<span class="text-sm text-muted-foreground">{link.description}</span>
											</span>
										</a>
									{/snippet}
								</DropdownMenu.Item>
							{/each}
						</DropdownMenu.Content>
					</DropdownMenu.Root>
				</div>
			{/if}

			<DropdownMenu.Root>
				<DropdownMenu.Trigger class={avatarClass} aria-label="Account menu">
					<UserAvatar {email} size={32} />
				</DropdownMenu.Trigger>
				<DropdownMenu.Content align="end" class="w-64">
					<div class="px-1.5 py-1.5">
						<p class="truncate text-sm font-semibold">{email}</p>
						<p class="text-sm text-muted-foreground capitalize">{session.user?.role}</p>
					</div>
					<DropdownMenu.Separator />
					<DropdownMenu.Item>
						{#snippet child({ props })}
							<a href={profileLink.href} {...props}><RiUserLine /> {profileLink.label}</a>
						{/snippet}
					</DropdownMenu.Item>
					<DropdownMenu.Label class="text-sm">Theme</DropdownMenu.Label>
					<div class="px-1.5 pb-1.5">
						<ThemeToggle class={themeClass} />
					</div>
					<DropdownMenu.Separator />
					<DropdownMenu.Item variant="destructive" onSelect={logout}>
						<RiLogoutBoxRLine /> Log out
					</DropdownMenu.Item>
				</DropdownMenu.Content>
			</DropdownMenu.Root>

			<Sheet.Root bind:open={sheetOpen}>
				<Sheet.Trigger>
					{#snippet child({ props })}
						<Button
							{...props}
							variant="ghost"
							size="icon-sm"
							class="lg:hidden"
							aria-label="Open navigation"
						>
							<RiMenuLine />
						</Button>
					{/snippet}
				</Sheet.Trigger>
				<Sheet.Content side="right" class="gap-0">
					<Sheet.Header class="border-b border-border/80">
						<Sheet.Title class="flex items-center gap-2.5">
							<BrandMark size="sm" />
							<span class="font-display text-[15px] font-semibold tracking-tight">Adus</span>
						</Sheet.Title>
						<Sheet.Description class="sr-only">Site navigation</Sheet.Description>
					</Sheet.Header>
					<nav aria-label="Mobile" class="grid gap-1 overflow-y-auto p-3">
						{#each coreLinks as link (link.href)}
							{@render sheetLink(link)}
						{/each}
						{#if isAdmin}
							<div class="my-1.5 h-px bg-border/80" aria-hidden="true"></div>
							{#each adminLinks as link (link.href)}
								{@render sheetLink(link)}
							{/each}
						{/if}
						<div class="my-1.5 h-px bg-border/80" aria-hidden="true"></div>
						{@render sheetLink(profileLink)}
					</nav>
					<Sheet.Footer class="gap-2.5 border-t border-border/80">
						<ThemeToggle class={themeClass} />
						<p class="truncate text-sm text-muted-foreground">{email}</p>
						<Button variant="outline" size="sm" class="w-full text-sm" onclick={logout}>
							Log out
						</Button>
					</Sheet.Footer>
				</Sheet.Content>
			</Sheet.Root>
		</div>
	</div>
</header>

{#snippet sheetLink(link: Link)}
	<a
		href={link.href}
		aria-current={isActive(link.href) ? 'page' : undefined}
		class={cn(navPillClass(isActive(link.href)), 'w-full gap-2.5 text-sm')}
		onclick={() => (sheetOpen = false)}
	>
		<link.icon class="size-4 shrink-0" aria-hidden="true" />
		{link.label}
	</a>
{/snippet}

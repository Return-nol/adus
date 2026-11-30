<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { session } from '#lib/session.svelte.js';
	import type { Provider } from '#lib/components/provider-dialog.svelte';
	import * as Page from '#lib/components/page/index.js';
	import * as Section from '#lib/components/section/index.js';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import ExclusionsSection from '#lib/components/settings/exclusions-section.svelte';
	import GeneralSection from '#lib/components/settings/general-section.svelte';
	import LimitsSection from '#lib/components/settings/limits-section.svelte';
	import ThreadsSection from '#lib/components/settings/threads-section.svelte';
	import {
		errorTargets,
		isDirty,
		settingsSections,
		toForm,
		toPayload,
		validate,
		type Settings,
		type SettingsErrors,
		type SettingsForm
	} from '#lib/components/settings/form.js';
	import * as AlertDialog from '#lib/components/ui/alert-dialog/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';

	const isAdmin = $derived(session.user?.role === 'admin');
	// API responses are only ever reassigned, never mutated: `$state.raw` skips the proxy.
	let providers = $state.raw<Provider[]>([]);
	let loaded = $state(false);
	let loadError = $state(false);
	let busy = $state(false);
	let resetOpen = $state(false);
	// The last values the server gave us (replaced, never mutated), and the form being edited
	// (deeply reactive: sections bind to its fields).
	let saved = $state.raw<Settings | null>(null);
	let form = $state<SettingsForm | null>(null);
	// Client errors show after the first save attempt and then follow edits live.
	let attempted = $state(false);
	let serverErrors = $state.raw<SettingsErrors>({});

	const dirty = $derived(form !== null && saved !== null && isDirty(form, saved));
	const errors = $derived<SettingsErrors>({
		...(attempted && form ? validate(form) : {}),
		...serverErrors
	});

	function fail(e: unknown) {
		toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
	}

	function fill(s: Settings) {
		saved = s;
		form = toForm(s);
		attempted = false;
		serverErrors = {};
	}

	async function load() {
		loadError = false;
		try {
			const [p, s] = await Promise.all([
				api<Provider[]>('GET', '/ai-providers'),
				api<Settings>('GET', '/settings')
			]);
			providers = p;
			fill(s);
			loaded = true;
		} catch (e) {
			loadError = true;
			fail(e);
		}
	}

	onMount(() => {
		if (isAdmin) load();
	});

	// Bring the first invalid field into view (its section may be far from the action bar).
	async function revealFirstError(errs: SettingsErrors) {
		await tick();
		const key = (Object.keys(errorTargets) as (keyof SettingsForm)[]).find((k) => errs[k]);
		const el = key && document.getElementById(errorTargets[key] ?? '');
		if (!el) return;
		el.scrollIntoView({ block: 'center' });
		el.focus({ preventScroll: true });
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!form || !saved) return;
		attempted = true;
		serverErrors = {};
		const clientErrors = validate(form);
		if (Object.keys(clientErrors).length) {
			revealFirstError(clientErrors);
			return;
		}
		busy = true;
		try {
			fill(await api<Settings>('PUT', '/settings', toPayload(form, saved)));
			toast.success('Settings saved');
		} catch (e) {
			if (e instanceof ApiError && e.code === 'invalid_glob') {
				serverErrors = { ignoreText: e.message };
				revealFirstError(serverErrors);
			} else fail(e);
		} finally {
			busy = false;
		}
	}

	function discard() {
		if (saved) fill(saved);
	}

	// Still on the defaults with only local edits: just refill them, nothing to save.
	function startReset() {
		if (!form || !saved) return;
		if (saved.ignore_paths_is_default) {
			form.ignoreText = saved.ignore_paths.join('\n');
			serverErrors = {};
		} else {
			resetOpen = true;
		}
	}

	async function resetIgnore() {
		busy = true;
		try {
			// The PUT needs the other fields; send the saved ones and take only the ignore list
			// from the reply, so unsaved edits elsewhere on the page survive.
			const current = await api<Settings>('GET', '/settings');
			const r = await api<Settings>('PUT', '/settings', {
				default_provider_id: current.default_provider_id,
				max_files_per_review: current.max_files_per_review,
				max_patch_lines_per_file: current.max_patch_lines_per_file,
				ignore_paths: null
			});
			if (saved && form) {
				saved = {
					...saved,
					ignore_paths: r.ignore_paths,
					ignore_paths_is_default: r.ignore_paths_is_default
				};
				form.ignoreText = r.ignore_paths.join('\n');
			}
			serverErrors = {};
			toast.success('Ignore list reset to defaults');
		} catch (e) {
			fail(e);
		} finally {
			busy = false;
		}
	}
</script>

<Page.Root>
	<Page.Header>
		<Page.Title>Settings</Page.Title>
		<Page.Description>
			Configure default review behavior, token budgets, file exclusions, and thread learning.
		</Page.Description>
	</Page.Header>

	{#if !isAdmin}
		<Empty.Root>
			<Empty.Description>Settings are for admins only.</Empty.Description>
		</Empty.Root>
	{:else if loadError}
		<Empty.Root>
			<Empty.Header>
				<Empty.Title>Could not load settings</Empty.Title>
				<Empty.Description>Check that the server is running, then try again.</Empty.Description>
			</Empty.Header>
			<Empty.Content>
				<Button variant="outline" size="sm" onclick={load}>Retry</Button>
			</Empty.Content>
		</Empty.Root>
	{:else if !loaded || !form || !saved}
		<div aria-busy="true">
			<span class="sr-only" role="status">Loading…</span>
			<Page.SectionNav sections={settingsSections} label="Settings sections" loading />
			<div class="grid grid-cols-1 gap-6">
				{#each settingsSections as s (s.id)}
					<Section.Root aria-hidden="true">
						<Section.Header class="gap-y-2">
							<Skeleton class="h-5 w-48" />
							<Skeleton class="h-3 w-full max-w-80" />
						</Section.Header>
						<Section.Content>
							{#if s.id === 'sec-exclusions'}
								<div class="grid gap-3">
									<div class="flex flex-wrap items-center justify-between gap-2">
										<Skeleton class="h-4 w-40" />
										<Skeleton class="h-8 w-56 rounded-lg" />
									</div>
									<div class="grid gap-2.5 sm:grid-cols-2">
										<Skeleton class="h-9 w-full rounded-sm" />
										<Skeleton class="h-9 w-full rounded-sm" />
									</div>
									<Skeleton class="h-72 w-full rounded-xl sm:h-80" />
									<Skeleton class="h-24 w-full rounded-xl" />
									<Skeleton class="h-4 w-44" />
									<Skeleton class="h-11 w-full rounded-sm" />
								</div>
							{:else}
								<div class="grid grid-cols-1 gap-x-6 gap-y-5 lg:grid-cols-2">
									{#each { length: s.id === 'sec-general' ? 2 : 4 }}
										<div class="grid gap-2">
											<Skeleton class="h-4 w-40" />
											<Skeleton class="h-9 w-full rounded-sm" />
										</div>
									{/each}
								</div>
							{/if}
						</Section.Content>
					</Section.Root>
				{/each}
				<Skeleton class="h-14 w-full rounded-xl" />
			</div>
		</div>
	{:else}
		<Page.SectionNav sections={settingsSections} label="Settings sections" />
		<form id="settings-form" class="grid grid-cols-1 gap-6" novalidate onsubmit={save}>
			<GeneralSection bind:form {providers} />
			<LimitsSection bind:form {errors} />
			<ExclusionsSection bind:form {saved} {busy} {errors} onReset={startReset} />
			<ThreadsSection bind:form {errors} />
			<Page.ActionBar {dirty} {busy} onDiscard={discard} />
		</form>
	{/if}
</Page.Root>

<AlertDialog.Root bind:open={resetOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Reset to defaults?</AlertDialog.Title>
			<AlertDialog.Description>
				Replace your list with the default patterns?
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<AlertDialog.Action onclick={resetIgnore}>Reset</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>

<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { api, ApiError, toastError } from '#lib/api.js';
	import { confirm } from '#lib/confirm.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import ExclusionsSection from '#lib/components/settings/exclusions-section.svelte';
	import GeneralSection from '#lib/components/settings/general-section.svelte';
	import LimitsSection from '#lib/components/settings/limits-section.svelte';
	import ThreadsSection from '#lib/components/settings/threads-section.svelte';
	import {
		errorTargets,
		isDirty,
		putSettings,
		settingsSections,
		toForm,
		toPayload,
		validate,
		type Settings,
		type SettingsErrors,
		type SettingsForm
	} from '#lib/components/settings/form.js';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	let busy = $state(false);
	// The last values the server gave us (replaced, never mutated), and the form being edited
	// (deeply reactive: sections bind to its fields). Seeded once: this page never reloads its data.
	let saved = $state.raw<Settings>(untrack(() => data.settings));
	let form = $state<SettingsForm>(toForm(untrack(() => data.settings)));
	// Client errors show after the first save attempt and then follow edits live.
	let attempted = $state(false);
	let serverErrors = $state.raw<SettingsErrors>({});

	const dirty = $derived(isDirty(form, saved));
	const errors = $derived<SettingsErrors>({
		...(attempted ? validate(form) : {}),
		...serverErrors
	});

	function fill(s: Settings) {
		saved = s;
		form = toForm(s);
		attempted = false;
		serverErrors = {};
	}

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
			} else toastError(e);
		} finally {
			busy = false;
		}
	}

	function discard() {
		fill(saved);
	}

	// Still on the defaults with only local edits: just refill them, nothing to save.
	function startReset() {
		if (saved.ignore_paths_is_default) {
			form.ignoreText = saved.ignore_paths.join('\n');
			serverErrors = {};
		} else {
			confirm({
				title: 'Reset to defaults?',
				text: 'Replace your list with the default patterns?',
				action: 'Reset',
				destructive: false,
				run: resetIgnore
			});
		}
	}

	async function resetIgnore() {
		busy = true;
		try {
			// The PUT needs the other fields; send the saved ones and take only the ignore list
			// from the reply, so unsaved edits elsewhere on the page survive.
			const r = await putSettings({ ignore_paths: null });
			saved = {
				...saved,
				ignore_paths: r.ignore_paths,
				ignore_paths_is_default: r.ignore_paths_is_default
			};
			form.ignoreText = r.ignore_paths.join('\n');
			serverErrors = {};
			toast.success('Ignore list reset to defaults');
		} catch (e) {
			toastError(e);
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

	<Page.SectionNav sections={settingsSections} label="Settings sections" />
	<form id="settings-form" class="grid grid-cols-1 gap-6" novalidate onsubmit={save}>
		<GeneralSection bind:form providers={data.providers} />
		<LimitsSection bind:form {errors} />
		<ExclusionsSection bind:form {saved} {busy} {errors} onReset={startReset} />
		<ThreadsSection bind:form {errors} />
		<Page.ActionBar {dirty} {busy} onDiscard={discard} />
	</form>
</Page.Root>

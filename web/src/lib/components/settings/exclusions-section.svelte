<script lang="ts">
	import * as Section from '#lib/components/section/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import IgnorePathsEditor from './ignore-paths-editor.svelte';
	import IgnoreTest from './ignore-test.svelte';
	import KeywordInput from './keyword-input.svelte';
	import {
		ignoreChanged,
		lines,
		type Settings,
		type SettingsErrors,
		type SettingsForm
	} from './form.js';

	let {
		form = $bindable(),
		saved,
		busy,
		errors,
		onReset
	}: {
		form: SettingsForm;
		saved: Settings;
		busy: boolean;
		errors: SettingsErrors;
		onReset: () => void;
	} = $props();

	const patterns = $derived(lines(form.ignoreText));
	const changed = $derived(ignoreChanged(form, saved));
</script>

<Section.Root id="sec-exclusions">
	<Section.Header>
		<Section.Title>Exclusions &amp; Filters</Section.Title>
		<Section.Description>
			Skip generated files, binaries, or pull requests before they reach the reviewer.
		</Section.Description>
	</Section.Header>
	<Section.Content>
		<div class="grid grid-cols-1 gap-6">
			<IgnorePathsEditor
				bind:text={form.ignoreText}
				{patterns}
				isDefault={saved.ignore_paths_is_default}
				{changed}
				{busy}
				error={errors.ignoreText ?? ''}
				{onReset}
			/>

			<IgnoreTest savedPaths={saved.ignore_paths} pending={changed} />

			<Separator />

			<div class="grid gap-2">
				<Label for="s-keywords">Ignored title keywords</Label>
				<KeywordInput id="s-keywords" bind:keywords={form.keywords} />
				<p class="text-xs text-muted-foreground">
					Press Enter or comma to add. Pull requests whose title contains one (any case) are not
					reviewed automatically.
				</p>
			</div>
		</div>
	</Section.Content>
</Section.Root>

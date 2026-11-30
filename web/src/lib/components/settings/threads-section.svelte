<script lang="ts">
	import NumberField from '#lib/components/number-field.svelte';
	import * as Section from '#lib/components/section/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import {
		curatorEffortLabels,
		numberFields as f,
		type SettingsErrors,
		type SettingsForm
	} from './form.js';

	let { form = $bindable(), errors }: { form: SettingsForm; errors: SettingsErrors } = $props();
</script>

<Section.Root id="sec-threads">
	<Section.Header>
		<Section.Title>Thread Conversations &amp; Learning</Section.Title>
		<Section.Description>
			Manage automated thread replies, push re-validation, and curated PR memories.
		</Section.Description>
	</Section.Header>
	<Section.Content>
		<div class="grid grid-cols-1 gap-x-6 gap-y-5 lg:grid-cols-2">
			<NumberField
				{...f.maxThreadReplies}
				error={errors.maxThreadReplies}
				bind:value={form.maxThreadReplies}
			>
				{#snippet help()}
					Maximum Adudu replies per PR review thread. 0 disables thread replies.
				{/snippet}
			</NumberField>
			<NumberField
				{...f.maxValidateThreads}
				error={errors.maxValidateThreads}
				bind:value={form.maxValidateThreads}
			>
				{#snippet help()}
					Maximum open finding threads re-checked when new commits are pushed. 0 disables push
					validation.
				{/snippet}
			</NumberField>
			<NumberField
				{...f.maxLearnedPerPr}
				error={errors.maxLearnedPerPr}
				bind:value={form.maxLearnedPerPr}
			>
				{#snippet help()}
					Maximum curated memories proposed when a pull request closes.
				{/snippet}
			</NumberField>
			<div class="grid min-w-0 content-start gap-2">
				<Label>Curator reasoning effort</Label>
				<Select.Root type="single" bind:value={form.curatorEffort}>
					<Select.Trigger class="w-full" aria-label="Curator reasoning effort">
						{curatorEffortLabels[form.curatorEffort]}
					</Select.Trigger>
					<Select.Content>
						{#each Object.entries(curatorEffortLabels) as [value, label] (value)}
							<Select.Item {value} {label}>{label}</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
			</div>
		</div>
	</Section.Content>
</Section.Root>

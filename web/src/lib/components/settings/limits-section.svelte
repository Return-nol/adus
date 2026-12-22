<script lang="ts">
	import NumberField from '#lib/components/number-field.svelte';
	import * as Section from '#lib/components/section/index.js';
	import SegmentedControl from '#lib/components/segmented-control.svelte';
	import { Label } from '#lib/components/ui/label/index.js';
	import { numberFields as f, type SettingsErrors, type SettingsForm } from './form.js';

	let { form = $bindable(), errors }: { form: SettingsForm; errors: SettingsErrors } = $props();
</script>

<Section.Root id="sec-limits">
	<Section.Header>
		<Section.Title>Limits &amp; Budgets</Section.Title>
		<Section.Description>
			Control review scope, diff thresholds, and per-review token caps.
		</Section.Description>
	</Section.Header>
	<Section.Content>
		<div class="grid grid-cols-1 gap-x-6 gap-y-5 lg:grid-cols-2">
			<NumberField {...f.maxFiles} error={errors.maxFiles} bind:value={form.maxFiles} />
			<NumberField
				{...f.maxPatchLines}
				error={errors.maxPatchLines}
				bind:value={form.maxPatchLines}
			/>
			<NumberField
				{...f.smallPrMaxLines}
				error={errors.smallPrMaxLines}
				bind:value={form.smallPrMaxLines}
			>
				{#snippet help()}
					PRs with at most this many changed lines in up to 3 files, outside sensitive paths, are
					reviewed from the diff only, in one Generalist pass. 0 = always full review.
					<code>@adudu review</code> always runs the full review.
				{/snippet}
			</NumberField>
			<NumberField
				{...f.maxInputTokens}
				error={errors.maxInputTokens}
				bind:value={form.maxInputTokens}
			>
				{#snippet help()}
					Input tokens one review may send to the model, cached tokens included. When reached,
					reviewers stop reading the repository, remaining findings are verified from the diff only,
					and the review posts what it has. 0 = no limit.
				{/snippet}
			</NumberField>
			<div class="grid min-w-0 content-start gap-2">
				<Label>Reasoning token limit</Label>
				<SegmentedControl
					bind:value={form.reasoningMode}
					aria-label="Reasoning token limit"
					options={[
						{ value: 'default', label: 'Default' },
						{ value: 'custom', label: 'Custom' },
						{ value: 'unlimited', label: 'Unlimited' }
					]}
				/>
				<p class="text-xs leading-relaxed text-muted-foreground">
					Extra output tokens a reasoning model may spend thinking, on top of its answer. Unlimited
					does not apply to Anthropic, which always needs a cap.
				</p>
				{#if form.reasoningMode === 'custom'}
					<NumberField
						{...f.reasoningMaxTokens}
						error={errors.reasoningMaxTokens}
						bind:value={form.reasoningMaxTokens}
					/>
				{/if}
			</div>
		</div>
	</Section.Content>
</Section.Root>

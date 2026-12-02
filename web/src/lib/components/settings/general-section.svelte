<script lang="ts">
	import type { Provider } from '#lib/components/provider-dialog.svelte';
	import * as Section from '#lib/components/section/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import { Switch } from '#lib/components/ui/switch/index.js';
	import { reviewModeLabels, type SettingsForm } from './form.js';

	let { form = $bindable(), providers }: { form: SettingsForm; providers: Provider[] } = $props();
</script>

<Section.Root id="sec-general">
	<Section.Header>
		<Section.Title>General &amp; Review Engine</Section.Title>
		<Section.Description>
			Choose the default AI provider and review strategy across repositories.
		</Section.Description>
	</Section.Header>
	<Section.Content>
		<div class="grid grid-cols-1 gap-x-6 gap-y-5 lg:grid-cols-2">
			<div class="grid min-w-0 content-start gap-2">
				<Label>Default provider</Label>
				<Select.Root type="single" bind:value={form.providerId}>
					<Select.Trigger class="w-full" aria-label="Default provider">
						<span class="truncate">
							{providers.find((p) => p.id === form.providerId)?.name ?? 'None'}
						</span>
					</Select.Trigger>
					<Select.Content>
						<Select.Item value="" label="None">None</Select.Item>
						{#each providers as p (p.id)}
							<Select.Item value={p.id} label={p.name}>{p.name}</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
			</div>
			<div class="grid min-w-0 content-start gap-2">
				<Label>Review mode</Label>
				<Select.Root type="single" bind:value={form.reviewMode}>
					<Select.Trigger class="w-full" aria-label="Review mode">
						<span class="truncate">{reviewModeLabels[form.reviewMode]}</span>
					</Select.Trigger>
					<Select.Content>
						{#each Object.entries(reviewModeLabels) as [value, label] (value)}
							<Select.Item {value} {label}>{label}</Select.Item>
						{/each}
					</Select.Content>
				</Select.Root>
				<p class="text-xs leading-relaxed text-muted-foreground">
					Repositories can override this. <code>@adudu review deep</code> runs the specialists on any
					pull request.
				</p>
			</div>
		</div>
	</Section.Content>
</Section.Root>

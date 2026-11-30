<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { api, ApiError } from '#lib/api.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Label } from '#lib/components/ui/label/index.js';
	import RiFlaskLine from 'remixicon-svelte/icons/flask-line';

	let {
		savedPaths,
		pending
	}: {
		/** The saved ignore list the server tests against; a result is hidden once it changes. */
		savedPaths: string[];
		/** The editor holds unsaved list edits, which the test does not see. */
		pending: boolean;
	} = $props();

	let path = $state('');
	let testing = $state(false);
	type Outcome = { ignored: boolean; pattern: string | null };
	// Each result remembers the saved list it was tested against (API data: reassigned only).
	let tested = $state.raw<{ outcome: Outcome; against: string[] } | null>(null);
	// Stale after Save or Reset changed the saved list: hide it rather than show a wrong answer.
	const result = $derived(tested?.against === savedPaths ? tested.outcome : null);

	async function run() {
		if (!path.trim()) return;
		testing = true;
		const against = savedPaths;
		try {
			tested = { outcome: await api<Outcome>('POST', '/settings/ignore-test', { path }), against };
		} catch (e) {
			tested = null;
			toast.error(e instanceof ApiError ? e.message : 'Could not reach the server');
		} finally {
			testing = false;
		}
	}
</script>

<div class="grid gap-2.5 rounded-xl border border-border bg-background/60 p-4">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5">
			<Label for="s-test" class="gap-1.5 text-xs font-semibold">
				<RiFlaskLine class="size-3.5 text-primary" />
				Test a file
			</Label>
			<span class="text-[11px] text-muted-foreground">
				Tests the saved list, not unsaved edits.
			</span>
		</div>
		{#if pending}
			<span
				class="inline-flex items-center gap-1.5 rounded-full border border-border bg-muted px-2 py-0.5 text-[11px] font-medium text-muted-foreground"
			>
				<span class="size-1.5 rounded-full bg-primary"></span>
				Unsaved changes not reflected
			</span>
		{/if}
	</div>
	<div class="flex gap-2">
		<Input
			id="s-test"
			class="min-w-0 flex-1 font-mono"
			placeholder="src/generated/api.ts"
			spellcheck={false}
			bind:value={path}
			oninput={() => {
				if (!path.trim()) tested = null;
			}}
			onkeydown={(e) => {
				if (e.key === 'Enter') {
					e.preventDefault();
					run();
				}
			}}
		/>
		<Button
			type="button"
			variant="outline"
			class="shrink-0"
			disabled={testing || !path.trim()}
			onclick={run}
		>
			Test
		</Button>
	</div>
	{#if result}
		<div aria-live="polite">
			{#if result.ignored}
				<p
					class="inline-flex max-w-full flex-wrap items-center gap-x-2 gap-y-1 rounded-lg border border-primary/30 bg-primary/10 px-2.5 py-1.5 text-xs"
				>
					<span class="font-semibold text-primary">Ignored</span>
					<span class="min-w-0 text-muted-foreground">
						— matched <code class="break-all">{result.pattern}</code>
					</span>
				</p>
			{:else}
				<p
					class="inline-flex items-center gap-2 rounded-lg border border-border bg-muted px-2.5 py-1.5 text-xs"
				>
					<span class="font-semibold text-foreground">Included</span>
					<span class="text-muted-foreground">— will be reviewed</span>
				</p>
			{/if}
		</div>
	{/if}
</div>

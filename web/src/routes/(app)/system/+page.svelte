<script lang="ts">
	import { toastError } from '#lib/api.js';
	import { loadHealth } from '#lib/health.svelte.js';
	import * as Page from '#lib/components/page/index.js';
	import StatusPill from '#lib/components/status-pill.svelte';
	import CheckGroup from '#lib/components/system/check-group.svelte';
	import { groups } from '#lib/components/system/check.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';
	import RiAlertLine from 'remixicon-svelte/icons/alert-line';
	import RiCheckLine from 'remixicon-svelte/icons/check-line';
	import RiCloseCircleLine from 'remixicon-svelte/icons/close-circle-line';
	import RiRefreshLine from 'remixicon-svelte/icons/refresh-line';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	// "Run again" replaces it with a fresh report; a reload brings back the cached one.
	let report = $derived(data.report);
	let busy = $state(false);

	const counts = $derived({
		ok: report.checks.filter((c) => c.status === 'ok').length,
		warn: report.checks.filter((c) => c.status === 'warn').length,
		fail: report.checks.filter((c) => c.status === 'fail').length
	});
	const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

	// The verdict says whether reviews run; warnings (a dead-letter backlog, missing git) don't
	// change it but still deserve attention, so they tint an otherwise healthy summary.
	const summary = $derived.by(() => {
		if (report.verdict === 'not_running')
			return {
				tone: 'danger' as const,
				title: 'Reviews not running',
				hint: 'No review can run until the failed checks below are fixed.'
			};
		if (report.verdict === 'degraded')
			return {
				tone: 'warning' as const,
				title: `Degraded · ${plural(counts.fail, 'failure')}`,
				hint: 'Reviews run, but some repositories or connections have a problem.'
			};
		if (counts.warn > 0)
			return {
				tone: 'warning' as const,
				title: `Operational · ${plural(counts.warn, 'warning')}`,
				hint: 'The review pipeline works, but the warnings below need attention.'
			};
		return {
			tone: 'success' as const,
			title: 'All systems operational',
			hint: 'Everything needed to review pull requests is working.'
		};
	});

	const time = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });

	const checkedAt = $derived(new Date(report.checked_at));

	async function runAgain() {
		busy = true;
		try {
			report = await loadHealth(true);
		} catch (e) {
			toastError(e);
		} finally {
			busy = false;
		}
	}
</script>

<Page.Root>
	<Page.Header divider>
		<Page.Title>System status</Page.Title>
		<Page.Description>
			Verify infrastructure, queue workers, AI provider keys, and repository webhooks.
		</Page.Description>
		<Page.Description class="flex items-center gap-1.5 text-xs">
			<span
				class={cn(
					'size-1.5 rounded-full',
					summary.tone === 'success' && 'bg-success',
					summary.tone === 'warning' && 'bg-warning',
					summary.tone === 'danger' && 'bg-destructive'
				)}
				aria-hidden="true"
			></span>
			Last checked <time datetime={checkedAt.toISOString()}>{time.format(checkedAt)}</time>
		</Page.Description>
		<Page.Actions>
			<Button variant="outline" disabled={busy} onclick={runAgain}>
				<RiRefreshLine class={cn(busy && 'animate-spin')} />
				{busy ? 'Checking…' : 'Run again'}
			</Button>
		</Page.Actions>
	</Page.Header>

	<div class="grid grid-cols-1 gap-6">
		<!-- Overall health: the verdict plus how many checks passed, warned and failed. -->
		<section
			aria-label="Overall health"
			class={cn(
				'flex flex-col gap-4 rounded-xl border p-5 sm:flex-row sm:items-center sm:justify-between sm:px-6',
				summary.tone === 'success' && 'border-border bg-card',
				summary.tone === 'warning' && 'border-warning/35 bg-warning/5 dark:bg-warning/8',
				summary.tone === 'danger' && 'border-destructive/35 bg-destructive/5'
			)}
		>
			<div class="flex min-w-0 items-start gap-3.5">
				<span
					class={cn(
						'mt-0.5 inline-flex size-10 shrink-0 items-center justify-center rounded-xl border',
						summary.tone === 'success' && 'border-success/25 bg-success/12 text-success',
						summary.tone === 'warning' && 'border-warning/30 bg-warning/15 text-warning',
						summary.tone === 'danger' && 'border-destructive/30 bg-destructive/10 text-destructive'
					)}
					aria-hidden="true"
				>
					{#if summary.tone === 'success'}
						<RiCheckLine class="size-5" />
					{:else if summary.tone === 'warning'}
						<RiAlertLine class="size-5" />
					{:else}
						<RiCloseCircleLine class="size-5" />
					{/if}
				</span>
				<div class="min-w-0" aria-live="polite">
					<h2 class="text-lg font-semibold tracking-tight text-foreground">
						{busy ? 'Running diagnostics…' : summary.title}
					</h2>
					<p class="mt-0.5 text-[13px] leading-relaxed text-muted-foreground">{summary.hint}</p>
				</div>
			</div>
			<div class="flex shrink-0 flex-wrap items-center gap-2">
				<StatusPill tone={counts.ok > 0 ? 'success' : 'neutral'}>{counts.ok} passed</StatusPill>
				<StatusPill tone={counts.warn > 0 ? 'warning' : 'neutral'}>
					{plural(counts.warn, 'warning')}
				</StatusPill>
				<StatusPill tone={counts.fail > 0 ? 'danger' : 'neutral'}>
					{counts.fail} failed
				</StatusPill>
			</div>
		</section>

		{#each groups as g (g.id)}
			{@const checks = report.checks.filter((c) => c.group === g.id)}
			{#if checks.length > 0}
				<CheckGroup title={g.title} description={g.description} {checks} {busy} />
			{/if}
		{/each}
	</div>
</Page.Root>

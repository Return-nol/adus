<script lang="ts">
	import RepoName from '#lib/components/repo-name.svelte';
	import StatTile from '#lib/components/stat-tile.svelte';
	import StatusPill from '#lib/components/status-pill.svelte';
	import { Button, buttonVariants } from '#lib/components/ui/button/index.js';
	import * as Sheet from '#lib/components/ui/sheet/index.js';
	import { safeHttpUrl } from '#lib/utils.js';
	import RiArrowRightLine from 'remixicon-svelte/icons/arrow-right-line';
	import RiExternalLinkLine from 'remixicon-svelte/icons/external-link-line';
	import {
		ago,
		count,
		duration,
		fullDate,
		skipLabel,
		statusNote,
		statusMeta,
		triggerLabel,
		type Review
	} from './review.js';

	let {
		open = $bindable(false),
		review
	}: {
		open?: boolean;
		/** The run to show; kept while the sheet animates closed. */
		review: Review | null;
	} = $props();

	const prUrl = $derived(review ? safeHttpUrl(review.pr_url) : undefined);
	const host = $derived(review?.repository.kind === 'github' ? 'GitHub' : 'Azure DevOps');
</script>

<Sheet.Root bind:open>
	<Sheet.Content side="right" class="gap-0">
		{#if review}
			{@const meta = statusMeta[review.status]}
			{@const took = duration(review)}
			<Sheet.Header class="border-b border-border px-5 py-4 pr-12">
				<p class="text-[11px] font-medium tracking-wider text-muted-foreground uppercase">
					Review details
				</p>
				<Sheet.Title class="flex min-w-0 items-baseline gap-1.5">
					<RepoName name={review.repository.name} class="text-sm" />
					<span class="shrink-0 font-mono text-sm text-muted-foreground">#{review.pr_number}</span>
				</Sheet.Title>
				<Sheet.Description class="sr-only">
					Status, timing and token usage of this review run.
				</Sheet.Description>
			</Sheet.Header>

			<div class="flex-1 space-y-5 overflow-y-auto p-5 text-xs">
				{#if review.status === 'failed'}
					<div class="space-y-2 rounded-lg border border-destructive/25 bg-destructive/10 p-3.5">
						<p class="font-semibold text-destructive">Review failed</p>
						<p
							class="rounded-md border border-destructive/20 bg-background/70 p-2 font-mono leading-relaxed break-words whitespace-pre-wrap text-destructive"
						>
							{review.error ?? 'Unknown error'}
						</p>
						<a
							href="/ai-providers"
							class="inline-flex items-center gap-1 font-semibold text-primary hover:underline"
						>
							Check AI providers and keys <RiArrowRightLine class="size-3.5" />
						</a>
					</div>
				{:else if review.status === 'skipped'}
					<div class="space-y-1 rounded-lg border border-border bg-muted/60 p-3.5">
						<p class="font-semibold text-foreground">Review skipped</p>
						<p class="text-muted-foreground">
							{review.skip_reason ? skipLabel(review.skip_reason) : 'Skipped by review policy'}
						</p>
					</div>
				{:else if review.status === 'cancelled'}
					<div class="space-y-1 rounded-lg border border-border bg-muted/60 p-3.5">
						<p class="font-semibold text-foreground">Review stopped</p>
						<p class="text-muted-foreground">
							{statusNote(review)}. No review was posted on the pull request.
						</p>
					</div>
				{:else if review.status === 'done'}
					<div
						class="flex items-center justify-between gap-3 rounded-lg border border-success/25 bg-success/10 p-3.5 text-success"
					>
						<div>
							<p class="font-semibold">Review completed</p>
							<p class="mt-0.5 opacity-80">
								Posted {count(review.comments_posted)}
								{review.comments_posted === 1 ? 'comment' : 'comments'}
							</p>
						</div>
						{#if took}<span class="font-mono font-semibold">{took}</span>{/if}
					</div>
				{:else}
					<div class="flex items-center justify-between rounded-lg border border-border p-3.5">
						<p class="font-semibold text-foreground">Review in progress</p>
						<StatusPill tone={meta.tone} pulse={review.status === 'running'}>
							{meta.label}
						</StatusPill>
					</div>
				{/if}

				<dl class="divide-y divide-border/70 rounded-lg border border-border bg-background">
					{#snippet item(label: string, value: import('svelte').Snippet)}
						<div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
							<dt class="shrink-0 text-muted-foreground">{label}</dt>
							<dd class="min-w-0 text-right text-foreground">{@render value()}</dd>
						</div>
					{/snippet}
					{#snippet repoValue()}<RepoName name={review.repository.name} class="text-xs" />{/snippet}
					{#snippet prValue()}
						{#if prUrl}
							<a
								href={prUrl}
								target="_blank"
								rel="noopener noreferrer"
								class="font-mono font-medium text-primary hover:underline"
							>
								#{review.pr_number}
							</a>
						{:else}
							<span class="font-mono">#{review.pr_number}</span>
						{/if}
					{/snippet}
					{#snippet triggerValue()}{triggerLabel[review.trigger]}{/snippet}
					{#snippet shaValue()}
						{#if review.head_sha}
							<code title={review.head_sha}>{review.head_sha.slice(0, 7)}</code>
						{:else}—{/if}
					{/snippet}
					{#snippet startedValue()}
						{#if review.started_at}
							<time datetime={review.started_at}>{fullDate(review.started_at)}</time>
							<span class="text-muted-foreground">({ago(review.started_at)})</span>
						{:else}
							<span class="text-muted-foreground">Not started</span>
						{/if}
					{/snippet}
					{#snippet durationValue()}<span class="font-mono">{took ?? '—'}</span>{/snippet}
					{@render item('Repository', repoValue)}
					{@render item('Pull request', prValue)}
					{@render item('Trigger', triggerValue)}
					{@render item('Head commit', shaValue)}
					{@render item('Started', startedValue)}
					{@render item('Duration', durationValue)}
				</dl>

				<section class="space-y-2" aria-labelledby="review-tokens">
					<h3
						id="review-tokens"
						class="text-[11px] font-medium tracking-wider text-muted-foreground uppercase"
					>
						Token usage
					</h3>
					<div class="grid grid-cols-3 gap-2.5">
						{#each [{ label: 'Input', value: review.input_tokens }, { label: 'Output', value: review.output_tokens }, { label: 'Total', value: review.input_tokens + review.output_tokens }] as t (t.label)}
							<StatTile label={t.label} value={count(t.value)} />
						{/each}
					</div>
				</section>
			</div>

			<Sheet.Footer class="flex-row items-center justify-between px-5 py-3.5">
				{#if prUrl}
					<a
						href={prUrl}
						target="_blank"
						rel="noopener noreferrer"
						class={buttonVariants({ variant: 'outline', size: 'sm' })}
					>
						Open PR in {host}
						<RiExternalLinkLine />
					</a>
				{:else}
					<span></span>
				{/if}
				<Button size="sm" onclick={() => (open = false)}>Close</Button>
			</Sheet.Footer>
		{/if}
	</Sheet.Content>
</Sheet.Root>

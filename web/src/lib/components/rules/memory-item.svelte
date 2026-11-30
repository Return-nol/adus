<script lang="ts">
	import type { Snippet } from 'svelte';
	import RepoName from '#lib/components/repo-name.svelte';
	import { Badge } from '#lib/components/ui/badge/index.js';
	import { cn, safeHttpUrl } from '#lib/utils.js';
	import { hasCuratedDetails, kindLabel, prLink, sourceLabel, type Memory } from './knowledge.js';

	// One memory in the Memory, Pending or Rejected list: kind and origin, the note, optional
	// curated details, and the caller's actions (right on `sm+`, under a rule on phones).
	let {
		memory: m,
		repo,
		replaces,
		badges,
		actions
	}: {
		memory: Memory;
		/** Repository `display_name` for proposals: shows "from <repo> PR #n" instead of the source. */
		repo?: string | null;
		/** Content of the active memory a pending proposal would replace. */
		replaces?: string | null;
		/** Extra pills after the kind (e.g. "Needs approval"). */
		badges?: Snippet;
		/** Receives the memory, so one snippet can serve a whole list. */
		actions?: Snippet<[Memory]>;
	} = $props();

	let expanded = $state(false);
	const link = $derived(prLink(m));
	// Evidence links with a safe URL, one per URL so each can key the list.
	const evidence = $derived([
		...new Map(m.evidence.filter((ev) => safeHttpUrl(ev.url)).map((ev) => [ev.url, ev])).values()
	]);
	const detailsId = $props.id();
	const linkClass = 'font-mono font-medium text-primary underline-offset-4 hover:underline';
</script>

<div
	class={cn(
		'flex flex-col gap-3 px-(--card-spacing) py-4 transition-[opacity,background-color] hover:bg-muted/35 sm:flex-row sm:items-start sm:justify-between',
		m.status === 'active' && !m.enabled && 'opacity-60'
	)}
>
	<div class="min-w-0 flex-1 space-y-1.5">
		<div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
			<Badge variant="outline">{kindLabel[m.kind]}</Badge>
			{@render badges?.()}
			{#if m.superseded_by !== null}<Badge variant="outline">Superseded</Badge>{/if}
			{#if repo !== undefined}
				<span class="inline-flex min-w-0 items-center gap-1.5">
					from
					{#if repo}<RepoName name={repo} class="text-xs" />{:else}Global{/if}
					{#if link}
						<a href={link.href} target="_blank" rel="noopener noreferrer" class={linkClass}>
							{link.label}
						</a>
					{/if}
				</span>
			{:else}
				<span>{sourceLabel[m.source]}</span>
				{#if link}
					<a href={link.href} target="_blank" rel="noopener noreferrer" class={linkClass}>
						{link.label}
					</a>
				{/if}
				{#if m.created_by}<span class="truncate">· {m.created_by.email}</span>{/if}
			{/if}
		</div>

		{#if replaces !== undefined && m.supersedes}
			<div class="rounded-md border border-border bg-muted/40 px-2.5 py-2 text-xs">
				<div class="font-medium text-muted-foreground">Replaces active memory:</div>
				<div class="mt-0.5 text-muted-foreground line-through">{replaces ?? m.supersedes}</div>
			</div>
		{/if}

		<p class="text-[13px] leading-relaxed whitespace-pre-wrap text-foreground">{m.content}</p>

		{#if hasCuratedDetails(m)}
			<button
				type="button"
				class="text-xs font-medium text-primary underline-offset-4 hover:underline"
				aria-expanded={expanded}
				aria-controls={detailsId}
				onclick={() => (expanded = !expanded)}
			>
				{expanded ? 'Hide details' : 'Show details'}
			</button>
			{#if expanded}
				<dl
					id={detailsId}
					class="grid gap-1.5 rounded-md border border-border bg-muted/40 px-2.5 py-2 text-xs"
				>
					{#each [['Context', m.context], ['Reason', m.reason], ['Resolution', m.resolution]] as [term, text] (term)}
						{#if text}
							<div>
								<dt class="inline font-medium text-foreground">{term}:</dt>
								<dd class="inline whitespace-pre-wrap text-muted-foreground">{text}</dd>
							</div>
						{/if}
					{/each}
					{#if evidence.length > 0}
						<div class="flex flex-wrap items-center gap-2">
							<dt class="font-medium text-foreground">Evidence:</dt>
							{#each evidence as ev (ev.url)}
								<dd>
									<a
										href={ev.url}
										target="_blank"
										rel="noopener noreferrer"
										class="text-primary underline-offset-4 hover:underline"
									>
										{ev.pr_number != null ? `PR #${ev.pr_number}` : 'Link'}
									</a>
								</dd>
							{/each}
						</div>
					{/if}
				</dl>
			{/if}
		{/if}
	</div>

	{#if actions}
		<div
			class="flex shrink-0 items-center justify-end gap-1.5 border-t border-border/60 pt-3 sm:border-t-0 sm:pt-0"
		>
			{@render actions(m)}
		</div>
	{/if}
</div>

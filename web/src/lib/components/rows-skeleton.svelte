<script lang="ts">
	import * as Rows from '#lib/components/rows/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';

	// Placeholder for a `Rows.*` list while a page loads. The first header is the row's name;
	// `actions` names the column that sits top-right on phones (an empty header by default).
	let {
		columns,
		headers,
		actions = '',
		rows = 4
	}: { columns: string; headers: string[]; actions?: string; rows?: number } = $props();

	const widths = ['w-40', 'w-28', 'w-36', 'w-32'];
</script>

<Rows.Root {columns} aria-hidden="true">
	<Rows.Header>
		{#each headers as h, i (i)}
			<Rows.Head>{h}</Rows.Head>
		{/each}
	</Rows.Header>
	{#each { length: rows } as _, row (row)}
		<Rows.Row class="@4xl:hover:bg-transparent">
			{#each headers as h, col (col)}
				{#if col === 0}
					<Rows.Cell variant="primary" class="@4xl:py-3.5">
						<Skeleton class={`h-4 ${widths[row % widths.length]}`} />
					</Rows.Cell>
				{:else if h === actions}
					<Rows.Cell variant="actions" class="@4xl:py-3.5">
						<Skeleton class="h-7 w-16 rounded-md" />
					</Rows.Cell>
				{:else}
					<Rows.Cell label={h} class="@4xl:py-3.5">
						<Skeleton class="h-4 w-full max-w-24" />
					</Rows.Cell>
				{/if}
			{/each}
		</Rows.Row>
	{/each}
</Rows.Root>

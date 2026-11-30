<script lang="ts">
	import { cn } from '#lib/utils.js';

	// The Adus mark: a white bathtub on the orange brand tile. Decorative; pair it with the name.
	let { size = 'md', class: className }: { size?: 'sm' | 'md' | 'lg'; class?: string } = $props();

	const tile = { sm: 'size-7 rounded-md', md: 'size-8 rounded-lg', lg: 'size-12 rounded-xl' };
	const icon = { sm: 'size-4', md: 'size-5', lg: 'size-7' };
</script>

<span
	class={cn(
		'flex shrink-0 items-center justify-center bg-primary text-primary-foreground shadow-xs',
		tile[size],
		className
	)}
	aria-hidden="true"
>
	<svg
		class={icon[size]}
		viewBox="0 0 24 24"
		fill="none"
		stroke="currentColor"
		stroke-width="1.9"
		stroke-linecap="round"
		stroke-linejoin="round"
	>
		<path d="M4 12h16v3a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4v-3Z" fill="currentColor" fill-opacity="0.2" />
		<path d="M6 12V6a2 2 0 0 1 2-2h1a2 2 0 0 1 2 2v1" />
		<path d="M7 19v2" />
		<path d="M17 19v2" />
		<circle cx="15.5" cy="8.5" r="1.2" fill="currentColor" stroke="none" />
		<circle cx="18" cy="6.5" r="0.9" fill="currentColor" stroke="none" />
	</svg>
</span>

<script lang="ts" module>
	/**
	 * Gravatar URL for `email` (SHA-256 of the trimmed, lower-cased address). `d=404` makes Gravatar
	 * answer 404 when the address has no picture, so the initial stays. Null where Web Crypto is
	 * missing (a plain-HTTP origin other than localhost).
	 */
	async function gravatar(email: string, size: number): Promise<string | null> {
		if (!crypto.subtle) return null;
		const digest = await crypto.subtle.digest(
			'SHA-256',
			new TextEncoder().encode(email.trim().toLowerCase())
		);
		const hash = Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join(
			''
		);
		return `https://gravatar.com/avatar/${hash}?s=${size * 2}&d=404`;
	}
</script>

<script lang="ts">
	// Fills a round avatar container (which needs `relative overflow-hidden`): the initial,
	// covered by the Gravatar picture when there is one.
	let { email, size }: { email: string; /** Rendered size in px. */ size: number } = $props();

	const initial = $derived(email.charAt(0).toUpperCase() || '?');
	// The picture that failed to load (no Gravatar, or blocked); the initial shows instead.
	let failed = $state('');
</script>

{initial}
{#await gravatar(email, size) then src}
	{#if src && src !== failed}
		<img
			{src}
			alt=""
			referrerpolicy="no-referrer"
			class="absolute inset-0 size-full object-cover"
			onerror={() => (failed = src)}
		/>
	{/if}
{/await}

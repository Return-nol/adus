<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { HOME_PATH } from '#lib/session.svelte.js';

	onMount(() => goto(HOME_PATH, { replace: true }));
</script>

import { get, PAGE_DATA } from '#lib/api.js';
import type { Connection } from '#lib/components/connection-dialog.svelte';
import type { Provider } from '#lib/components/provider-dialog.svelte';
import type { Repo } from '#lib/components/repositories/connection-card.svelte';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch }) => {
	depends(PAGE_DATA);
	const [connections, repos, providers] = await Promise.all([
		get<Connection[]>(fetch, '/connections'),
		get<Repo[]>(fetch, '/repositories'),
		get<Provider[]>(fetch, '/ai-providers')
	]);
	return { connections, repos, providers };
};

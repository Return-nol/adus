import { get, PAGE_DATA } from '#lib/api.js';
import type { Plugin } from '#lib/components/plugins/types.js';
import { requireAdmin } from '#lib/session.svelte.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch, parent }) => {
	await requireAdmin(parent, 'Plugins are for admins only.');
	depends(PAGE_DATA);
	return { plugins: await get<Plugin[]>(fetch, '/plugins') };
};

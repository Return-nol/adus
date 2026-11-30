import { loadFailed, PAGE_DATA } from '#lib/api.js';
import { loadHealth } from '#lib/health.svelte.js';
import { requireAdmin } from '#lib/session.svelte.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, parent }) => {
	await requireAdmin(parent, 'Only admins can see the system status.');
	depends(PAGE_DATA);
	return { report: await loadHealth().catch(loadFailed) };
};

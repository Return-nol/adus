import { get, PAGE_DATA } from '#lib/api.js';
import type { Provider } from '#lib/components/provider-dialog.svelte';
import type { Settings } from '#lib/components/settings/form.js';
import { requireAdmin } from '#lib/session.svelte.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch, parent }) => {
	await requireAdmin(parent, 'Settings are for admins only.');
	depends(PAGE_DATA);
	const [providers, settings] = await Promise.all([
		get<Provider[]>(fetch, '/ai-providers'),
		get<Settings>(fetch, '/settings')
	]);
	return { providers, settings };
};

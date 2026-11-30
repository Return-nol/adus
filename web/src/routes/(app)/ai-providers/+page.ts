import { get, PAGE_DATA } from '#lib/api.js';
import type { Provider } from '#lib/components/provider-dialog.svelte';
import type { Settings } from '#lib/components/settings/form.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends }) => {
	depends(PAGE_DATA);
	const [providers, settings] = await Promise.all([
		get<Provider[]>('/ai-providers'),
		get<Settings>('/settings')
	]);
	return { providers, settings };
};

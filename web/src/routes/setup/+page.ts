import { redirect } from '@sveltejs/kit';
import { get } from '#lib/api.js';
import type { PageLoad } from './$types';

// Setup only exists until the first admin is created.
export const load: PageLoad = async () => {
	if (!(await get<{ needs_setup: boolean }>('/auth/status')).needs_setup) redirect(307, '/login');
};

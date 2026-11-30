import { get, PAGE_DATA } from '#lib/api.js';
import { requireAdmin, type User } from '#lib/session.svelte.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch, parent }) => {
	await requireAdmin(parent, 'Only admins can manage users.');
	depends(PAGE_DATA);
	return { users: await get<User[]>(fetch, '/users') };
};

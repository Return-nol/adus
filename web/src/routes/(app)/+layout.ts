import { redirect } from '@sveltejs/kit';
import { get } from '#lib/api.js';
import { session, type User } from '#lib/session.svelte.js';
import type { LayoutLoad } from './$types';

export const load: LayoutLoad = async ({ fetch }) => {
	const status = await get<{ needs_setup: boolean }>(fetch, '/auth/status');
	if (status.needs_setup) redirect(307, '/setup');
	const user = await get<User>(fetch, '/auth/me');
	session.user = user;
	return { user };
};

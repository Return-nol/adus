import { redirect } from '@sveltejs/kit';
import { api, get } from '#lib/api.js';
import { HOME_PATH, type User } from '#lib/session.svelte.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ fetch }) => {
	if ((await get<{ needs_setup: boolean }>(fetch, '/auth/status')).needs_setup)
		redirect(307, '/setup');
	// Already signed in: the login page has nothing to offer.
	const user = await api<User>('GET', '/auth/me', undefined, { redirectOn401: false, fetch }).catch(
		() => null
	);
	if (user) redirect(307, HOME_PATH);
};

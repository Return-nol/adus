import { error } from '@sveltejs/kit';
import { goto } from '$app/navigation';
import { api } from '#lib/api.js';

export type User = {
	id: string;
	email: string;
	role: 'admin' | 'user';
	disabled: boolean;
	github_login: string | null;
	created_at: string;
};

/** Current user, set by the `(app)` layout load and by login / setup / profile edits. */
export const session = $state<{ user: User | null }>({ user: null });

/** Where a signed-in user lands. */
export const HOME_PATH = '/reviews';

export function setUser(user: User): void {
	session.user = user;
}

/** For admin-only page loads: stops with a 403 before any admin endpoint is called. */
export async function requireAdmin(
	parent: () => Promise<{ user: User }>,
	message: string
): Promise<void> {
	if ((await parent()).user.role !== 'admin') error(403, message);
}

export async function logout(): Promise<void> {
	await api<void>('POST', '/auth/logout');
	session.user = null;
	await goto('/login');
}

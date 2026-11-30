import { redirect } from '@sveltejs/kit';
import { HOME_PATH } from '#lib/session.svelte.js';

export const load = () => redirect(307, HOME_PATH);

import { error, redirect } from '@sveltejs/kit';
import { toast } from 'svelte-sonner';
import { goto, invalidate } from '$app/navigation';
import { track } from '#lib/loading.svelte.js';

export class ApiError extends Error {
	status: number;
	code: string;

	constructor(status: number, code: string, message: string) {
		super(message);
		this.status = status;
		this.code = code;
	}
}

type Method = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';

/**
 * Calls `/api/v1{path}` with the session cookie. Throws `ApiError`; a 401 also redirects to /login
 * unless `redirectOn401` is false. Inside `load`, pass the `fetch` it receives.
 */
export async function api<T>(
	method: Method,
	path: string,
	body?: unknown,
	options: { redirectOn401?: boolean; fetch?: typeof fetch } = {}
): Promise<T> {
	const res = await (options.fetch ?? fetch)(`/api/v1${path}`, {
		method,
		credentials: 'include',
		headers: body === undefined ? undefined : { 'Content-Type': 'application/json' },
		body: body === undefined ? undefined : JSON.stringify(body)
	});

	if (!res.ok) {
		// Error body is `{"error":{"code","message"}}`; fall back for anything else (e.g. a proxy error page).
		const payload = await res.json().catch(() => null);
		const err = new ApiError(
			res.status,
			payload?.error?.code ?? 'unknown',
			payload?.error?.message ?? res.statusText
		);
		if (res.status === 401 && options.redirectOn401 !== false) await goto('/login');
		throw err;
	}

	if (res.status === 204) return undefined as T;
	return (await res.json()) as T;
}

/** The `depends` key every page `load` registers, so `reload()` reruns the current page's data. */
export const PAGE_DATA = 'app:page';

/** Message for a failed call: the API's own text, or a generic one when the server was unreachable. */
export const errorMessage = (e: unknown) =>
	e instanceof ApiError ? e.message : 'Could not reach the server';

export const toastError = (e: unknown) => toast.error(errorMessage(e));

/** For `load`: a 401 goes to /login, anything else is shown by the nearest `+error.svelte`. */
export function loadFailed(e: unknown): never {
	if (e instanceof ApiError && e.status === 401) redirect(307, '/login');
	error(e instanceof ApiError ? e.status : 503, errorMessage(e));
}

/** `GET /api/v1{path}` for `load` functions, with the `fetch` that `load` receives (see `loadFailed`). */
export const get = <T>(fetch: typeof globalThis.fetch, path: string) =>
	api<T>('GET', path, undefined, { redirectOn401: false, fetch }).catch(loadFailed);

/** Reruns the current page's `load` (after a mutation, or a Refresh); shown by the progress bar. */
export const reload = () => track(invalidate(PAGE_DATA));

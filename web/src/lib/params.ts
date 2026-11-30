import { goto } from '$app/navigation';
import { page } from '$app/state';

/**
 * Navigates to the current URL with `updates` applied to its search params, which reruns the
 * page's `load`. `null`, `''` and `page=1` remove the param, so defaults never show in the URL.
 */
export function setParams(updates: Record<string, string | null>): Promise<void> {
	const url = new URL(page.url.href);
	for (const [key, value] of Object.entries(updates)) {
		if (value === null || value === '' || (key === 'page' && value === '1'))
			url.searchParams.delete(key);
		else url.searchParams.set(key, value);
	}
	return goto(url, { reset: false });
}

/** `value` when it is one of `allowed`, otherwise null (hand-edited URLs fall back to the default). */
export const oneOf = <T extends string>(value: string | null, allowed: readonly T[]): T | null =>
	allowed.includes(value as T) ? (value as T) : null;

/** A whole number of at least 1, otherwise `fallback`. */
export function positiveInt(value: string | null, fallback: number): number {
	const n = Number(value);
	return value !== null && Number.isInteger(n) && n >= 1 ? n : fallback;
}

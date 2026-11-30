import { navigating } from '$app/state';

const reloads = $state({ count: 0 });

/** True while the page's data is loading: a navigation, or a `reload()` (see `#lib/api.js`). */
export const loading = {
	get active() {
		return reloads.count > 0 || navigating.to !== null;
	}
};

/** Counts `work` as loading until it settles. */
export async function track<T>(work: Promise<T>): Promise<T> {
	reloads.count++;
	try {
		return await work;
	} finally {
		reloads.count--;
	}
}

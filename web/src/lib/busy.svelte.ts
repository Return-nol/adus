import { SvelteSet } from 'svelte/reactivity';
import { reload, toastError } from '#lib/api.js';

/** Ids (rows, keys…) with a mutation in flight; their controls read `has` to disable themselves. */
export class Busy {
	#ids = new SvelteSet<string>();

	has(id: string): boolean {
		return this.#ids.has(id);
	}

	/** Runs `fn` once per `id` at a time, toasts a failure, then reloads (which also snaps a failed switch back). */
	async run(id: string, fn: () => Promise<unknown>): Promise<void> {
		if (this.#ids.has(id)) return;
		this.#ids.add(id);
		try {
			await fn();
		} catch (e) {
			toastError(e);
		}
		await reload();
		this.#ids.delete(id);
	}
}

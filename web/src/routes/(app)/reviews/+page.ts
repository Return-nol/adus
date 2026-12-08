import { redirect } from '@sveltejs/kit';
import { get, PAGE_DATA } from '#lib/api.js';
import type { RepoRef } from '#lib/components/repositories/connection-card.svelte';
import { PER_PAGE, reviewStatuses, type ReviewPage } from '#lib/components/reviews/review.js';
import { oneOf, positiveInt } from '#lib/params.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch, url }) => {
	depends(PAGE_DATA);
	const q = url.searchParams;
	// Fetched first: an unknown `repo` (a deleted repository, a hand-edited URL) means all of them.
	const repos = await get<RepoRef[]>(fetch, '/repositories');
	const repo = q.get('repo');
	const filters = {
		repo: repos.some((r) => r.id === repo) ? repo : null,
		status: oneOf(q.get('status'), reviewStatuses),
		hideSkipped: q.get('hide_skipped') !== 'false',
		page: positiveInt(q.get('page'), 1)
	};
	const params = new URLSearchParams({ page: String(filters.page), per_page: String(PER_PAGE) });
	if (filters.repo) params.set('repository_id', filters.repo);
	// A status filter already picks one status, so "hide skipped" only applies without one.
	if (filters.status) params.set('status', filters.status);
	else if (filters.hideSkipped) params.set('hide_skipped', 'true');

	const res = await get<ReviewPage>(fetch, `/reviews?${params}`);
	// Past the end (a hand-edited URL, or the list shrank under a poll): show the last page.
	const pages = Math.max(1, Math.ceil(res.total / PER_PAGE));
	if (filters.page > pages && res.total > 0) {
		const last = new URL(url);
		last.searchParams.set('page', String(pages));
		redirect(307, last);
	}
	return { ...res, repos, filters };
};

import { api, get, PAGE_DATA } from '#lib/api.js';
import type { RepoRef } from '#lib/components/repositories/connection-card.svelte';
import type { Memory, Rule } from '#lib/components/rules/knowledge.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch, url }) => {
	depends(PAGE_DATA);
	// Fetched first: an unknown `scope` (a deleted repository, a hand-edited URL) means Global.
	const repos = await get<RepoRef[]>(fetch, '/repositories');
	const scope = url.searchParams.get('scope');
	const repositoryId = repos.some((r) => r.id === scope) ? scope : null;
	const repoQuery = repositoryId ? `&repository_id=${repositoryId}` : '';

	// Learned memories come from every repository; the page narrows them to the scope.
	const [rules, memories, globalRules, pending, rejected, activeAll] = await Promise.all([
		get<Rule[]>(fetch, repositoryId ? `/rules?repository_id=${repositoryId}` : '/rules'),
		get<Memory[]>(fetch, `/memories?status=active${repoQuery}`),
		repositoryId ? get<Rule[]>(fetch, '/rules') : [],
		get<Memory[]>(fetch, '/memories?all=true&status=pending'),
		get<Memory[]>(fetch, '/memories?all=true&status=rejected'),
		// Only used to show what a proposal replaces, so a failure is not worth an error page.
		api<Memory[]>('GET', '/memories?all=true&status=active', undefined, { fetch }).catch(
			() => [] as Memory[]
		)
	]);
	const activeById = Object.fromEntries(activeAll.map((m) => [m.id, m]));
	return { repos, repositoryId, rules, memories, globalRules, pending, rejected, activeById };
};

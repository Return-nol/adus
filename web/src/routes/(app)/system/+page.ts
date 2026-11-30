import { get, PAGE_DATA } from '#lib/api.js';
import type { Report } from '#lib/components/system/check.js';
import { health } from '#lib/health.svelte.js';
import { requireAdmin } from '#lib/session.svelte.js';
import type { PageLoad } from './$types';

export const load: PageLoad = async ({ depends, fetch, parent }) => {
	await requireAdmin(parent, 'Only admins can see the system status.');
	depends(PAGE_DATA);
	const report = await get<Report>(fetch, '/admin/doctor');
	health.verdict = report.verdict;
	return { report };
};

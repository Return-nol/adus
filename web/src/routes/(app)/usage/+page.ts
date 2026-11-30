import { get, PAGE_DATA } from '#lib/api.js';
import {
	isoDay,
	rangeFromParams,
	type BreakdownBy,
	type BreakdownRow,
	type Daily
} from '#lib/components/usage/usage.js';
import { oneOf } from '#lib/params.js';
import type { PageLoad } from './$types';

const dimensions: readonly BreakdownBy[] = ['repository', 'provider', 'key', 'model'];

export const load: PageLoad = async ({ depends, fetch, url }) => {
	depends(PAGE_DATA);
	const range = rangeFromParams(url.searchParams);
	const by = oneOf(url.searchParams.get('by'), dimensions) ?? 'repository';
	const q = `from=${isoDay(range.start)}&to=${isoDay(range.end)}`;
	const [daily, rows] = await Promise.all([
		get<Daily[]>(fetch, `/usage/daily?${q}`),
		get<BreakdownRow[]>(fetch, `/usage/breakdown?${q}&by=${by}`)
	]);
	return { range, by, daily, rows };
};

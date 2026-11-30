import {
	endOfMonth,
	parseDate,
	startOfMonth,
	today,
	type CalendarDate,
	type DateValue
} from '@internationalized/date';

// Token usage: per-day totals for the chart and one breakdown dimension for the list.

export type Daily = {
	date: string;
	input_tokens: number;
	output_tokens: number;
	cache_read_tokens: number;
	calls: number;
	failed_calls: number;
};

export type BreakdownBy = 'repository' | 'provider' | 'key' | 'model';
export type BreakdownRow = {
	id?: string | null;
	label: string;
	input_tokens: number;
	output_tokens: number;
	cache_read_tokens: number;
	calls: number;
};

export const breakdownLabel: Record<BreakdownBy, string> = {
	repository: 'Repository',
	provider: 'Provider',
	key: 'Key',
	model: 'Model'
};
const breakdownPlural: Record<BreakdownBy, [string, string]> = {
	repository: ['repository', 'repositories'],
	provider: ['provider', 'providers'],
	key: ['key', 'keys'],
	model: ['model', 'models']
};
export const breakdownCount = (by: BreakdownBy, n: number) =>
	`${n.toLocaleString()} ${breakdownPlural[by][n === 1 ? 0 : 1]}`;

/** Name, share, input, cache read, output, total, calls. */
export const breakdownColumns = 'minmax(0,1fr) 8.5rem 6.5rem 6.5rem 6.5rem 6.5rem 4.5rem';
export const breakdownHeaders = ['Share', 'Input', 'Cache read', 'Output', 'Total', 'Calls'];

/** Usage days are UTC calendar days, matching the server. */
export type Range = { start: CalendarDate; end: CalendarDate };

export function thisMonth(): Range {
	const now = today('UTC');
	return { start: startOfMonth(now), end: endOfMonth(now) };
}

export const presets: { label: string; range: () => Range }[] = [
	{ label: 'This month', range: thisMonth },
	{
		label: 'Last month',
		range: () => {
			const prev = today('UTC').subtract({ months: 1 });
			return { start: startOfMonth(prev), end: endOfMonth(prev) };
		}
	},
	{ label: 'Last 7 days', range: () => lastDays(7) },
	{ label: 'Last 30 days', range: () => lastDays(30) },
	{ label: 'Last 90 days', range: () => lastDays(90) }
];

function lastDays(n: number): Range {
	const end = today('UTC');
	return { start: end.subtract({ days: n - 1 }), end };
}

export const sameDay = (a: DateValue, b: DateValue) => a.compare(b) === 0;
export const isoDay = (d: DateValue) => d.toString().slice(0, 10);

/**
 * The `from` / `to` URL params as a range; this month when either is missing or invalid, when
 * `from` is after `to`, or when the span is over the server's 366-day limit.
 */
export function rangeFromParams(params: URLSearchParams): Range {
	try {
		const start = parseDate(params.get('from') ?? '');
		const end = parseDate(params.get('to') ?? '');
		if (start.compare(end) <= 0 && end.compare(start.add({ days: 365 })) <= 0)
			return { start, end };
	} catch {
		// Not a YYYY-MM-DD date: fall through to the default.
	}
	return thisMonth();
}

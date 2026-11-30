import type { StatusTone } from '#lib/components/status-pill.svelte';

export type CheckStatus = 'ok' | 'warn' | 'fail';
export type CheckGroup = 'queue' | 'infrastructure' | 'integrations';
export type Verdict = 'ok' | 'degraded' | 'not_running';
export type Check = {
	name: string;
	status: CheckStatus;
	group: CheckGroup;
	impact: string | null;
	fix: string | null;
};
/** `GET /admin/doctor`: the cached result of the `adus doctor` checks, failures first (`?fresh=true` re-runs them). */
export type Report = {
	verdict: Verdict;
	checks: Check[];
	/** RFC 3339 time the cached report was produced. */
	checked_at: string;
};

export const groups: { id: CheckGroup; title: string; description: string }[] = [
	{
		id: 'queue',
		title: 'Queue & Workers',
		description: 'Background job processing, the dead-letter stream, and the Redis broker.'
	},
	{
		id: 'infrastructure',
		title: 'Core Infrastructure',
		description: 'Database connectivity, schema migrations, and the local Git runtime.'
	},
	{
		id: 'integrations',
		title: 'AI & Git Integrations',
		description: 'Default AI provider, usable API keys, Git connections, and repository webhooks.'
	}
];

export const statusTone: Record<CheckStatus, StatusTone> = {
	ok: 'success',
	warn: 'warning',
	fail: 'danger'
};

// Healthy checks whose name carries no detail still get a word on the right.
const okDetail: Record<string, string> = {
	Database: 'Connected',
	Redis: 'Connected',
	'Database migrations': 'Up to date'
};

/**
 * Display parts of a check name. The server names checks `Label: detail`
 * (`Workers: 2 running`, `Connection: Albert`); names without a colon are all label.
 */
export function splitName(c: Check): { label: string; detail: string | null } {
	const i = c.name.indexOf(': ');
	if (i < 0)
		return { label: c.name, detail: c.status === 'ok' ? (okDetail[c.name] ?? null) : null };
	return { label: c.name.slice(0, i), detail: c.name.slice(i + 2) };
}

/** A fix text split into prose and `backticked` commands (shown with a Copy button). */
export function fixParts(fix: string): { text: string; code: boolean }[] {
	return fix
		.split('`')
		.map((text, i) => ({ text, code: i % 2 === 1 }))
		.filter((p) => p.text !== '');
}

// "Open Settings and …" → a link to that page, so the fix is one click away.
const pages: [RegExp, string, string][] = [
	[/\bOpen Settings\b/, '/settings', 'Settings'],
	[/\bOpen AI Providers\b/, '/ai-providers', 'AI Providers'],
	[/\bOpen Repositories\b/, '/repositories', 'Repositories']
];

export function fixLink(fix: string): { href: string; label: string } | null {
	const hit = pages.find(([re]) => re.test(fix));
	return hit ? { href: hit[1], label: hit[2] } : null;
}

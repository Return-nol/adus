import { api } from '#lib/api.js';
import type { StatusTone } from '#lib/components/status-pill.svelte';
import type { Report, Verdict } from '#lib/components/system/check.js';

/**
 * Last known system verdict, shared by the top bar's health pill and the System status page.
 * `verdict` stays null until the first report arrives.
 */
export const health = $state<{ verdict: Verdict | null }>({ verdict: null });

/**
 * `GET /admin/doctor` (admin only). Returns the server's cached report; `fresh` re-runs every
 * check and replaces that cache. Updates `health` on success; errors are thrown to the caller.
 */
export async function loadHealth(fresh = false): Promise<Report> {
	const report = await api<Report>('GET', fresh ? '/admin/doctor?fresh=true' : '/admin/doctor');
	health.verdict = report.verdict;
	return report;
}

export const verdictPill: Record<Verdict, { label: string; tone: StatusTone }> = {
	ok: { label: 'System operational', tone: 'success' },
	degraded: { label: 'Service degraded', tone: 'warning' },
	not_running: { label: 'Not running', tone: 'danger' }
};

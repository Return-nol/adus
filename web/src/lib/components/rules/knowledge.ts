import { api } from '#lib/api.js';
import type { Busy } from '#lib/busy.svelte.js';
import { confirm } from '#lib/confirm.svelte.js';
import type { StatusTone } from '#lib/components/status-pill.svelte';
import { safeHttpUrl } from '#lib/utils.js';

// Review knowledge shown on the Review Rules page: rules (explicit instructions) and memories
// (team conventions, often learned from pull requests).

export type Severity = 'info' | 'warning' | 'critical';
export type Rule = {
	id: string;
	title: string;
	body: string;
	path_glob: string | null;
	severity: Severity;
	enabled: boolean;
};

export type MemoryKind = 'convention' | 'exception' | 'fix_pattern';
export type MemoryEvidence = { url: string; pr_number: number | null };
export type Memory = {
	id: string;
	scope: 'global' | 'repo';
	content: string;
	repository_id: string | null;
	source: 'manual' | 'pr_comment' | 'pr_learning';
	source_url: string | null;
	created_by: { id: string; email: string } | null;
	enabled: boolean;
	status: 'pending' | 'active' | 'rejected';
	kind: MemoryKind;
	context: string | null;
	reason: string | null;
	resolution: string | null;
	evidence: MemoryEvidence[];
	supersedes: string | null;
	superseded_by: string | null;
	created_at: string;
};

export const severities: Severity[] = ['critical', 'warning', 'info'];
export const severityLabel: Record<Severity, string> = {
	info: 'Info',
	warning: 'Warning',
	critical: 'Critical'
};
/** Severity is a status: critical uses the danger hue, info stays neutral (DESIGN.md › Semantic). */
export const severityTone: Record<Severity, StatusTone> = {
	info: 'neutral',
	warning: 'warning',
	critical: 'danger'
};

export const memoryKinds: MemoryKind[] = ['convention', 'exception', 'fix_pattern'];
export const kindLabel: Record<MemoryKind, string> = {
	convention: 'Convention',
	exception: 'Exception',
	fix_pattern: 'Fix pattern'
};

export const sourceLabel: Record<Memory['source'], string> = {
	manual: 'Manual',
	pr_comment: 'PR comment',
	pr_learning: 'Learned from PR'
};

/** Rule, path glob, severity, enabled, actions. */
export const ruleColumns = 'minmax(0,1fr) 11rem 7rem 5rem 5rem';
export const ruleHeaders = ['Rule', 'Path glob', 'Severity', 'Enabled', ''];

/** Whether a memory has curated details worth a "Show details" toggle. */
export function hasCuratedDetails(m: Memory): boolean {
	return Boolean(
		m.context || m.reason || m.resolution || m.evidence.some((ev) => safeHttpUrl(ev.url))
	);
}

/** The pull request a memory came from: "PR #12" when its evidence names one, else "View thread". */
export function prLink(m: Memory): { href: string; label: string } | null {
	const ev = m.evidence.find((e) => e.pr_number != null && safeHttpUrl(e.url));
	if (ev) return { href: ev.url, label: `PR #${ev.pr_number}` };
	const href = safeHttpUrl(m.source_url);
	return href ? { href, label: 'View thread' } : null;
}

/** Row delete buttons: ghost icon buttons that tint destructive on hover. */
export const deleteButtonClass =
	'text-muted-foreground hover:bg-destructive/10 hover:text-destructive dark:hover:bg-destructive/15';

/** Shared by the Memory and Rejected tabs. */
export function confirmDeleteMemory(m: Memory, busy: Busy) {
	confirm({
		title: 'Delete this memory?',
		text:
			m.status === 'rejected'
				? 'Deleting a rejected memory lets it be proposed again. This cannot be undone.'
				: 'It will be removed from future review context. This cannot be undone.',
		run: () => busy.run(m.id, () => api('DELETE', `/memories/${m.id}`))
	});
}

/** Shared by the Rules tab and the rule sheet. */
export function confirmDeleteRule(r: Rule, busy: Busy) {
	confirm({
		title: `Delete “${r.title}”?`,
		text: 'Adus will no longer enforce this rule when it reviews pull requests. This cannot be undone.',
		run: () => busy.run(r.id, () => api('DELETE', `/rules/${r.id}`))
	});
}

import type { StatusTone } from '#lib/components/status-pill.svelte';

export type ReviewStatus = 'queued' | 'running' | 'done' | 'failed' | 'skipped' | 'cancelled';
export type ReviewTrigger = 'opened' | 'updated' | 'command';

export type Review = {
	id: string;
	repository: { id: string; name: string; kind: 'github' | 'azure_devops' };
	pr_number: number;
	pr_url: string | null;
	trigger: ReviewTrigger;
	status: ReviewStatus;
	error: string | null;
	skip_reason: string | null;
	head_sha: string | null;
	comments_posted: number;
	input_tokens: number;
	output_tokens: number;
	started_at: string | null;
	finished_at: string | null;
	/** A stop was requested; the engine finishes the run within a couple of seconds. */
	cancel_requested: boolean;
	/** Email of the user who stopped it. */
	cancelled_by: string | null;
};

/** `GET /reviews`: one page, the filtered total, and the skipped count for the repo filter. */
export type ReviewPage = { items: Review[]; total: number; skipped: number };

/** `GET /reviews` page size. */
export const PER_PAGE = 20;

export const reviewStatuses: ReviewStatus[] = [
	'queued',
	'running',
	'done',
	'failed',
	'skipped',
	'cancelled'
];

export const statusMeta: Record<ReviewStatus, { label: string; tone: StatusTone }> = {
	queued: { label: 'Queued', tone: 'neutral' },
	running: { label: 'Running', tone: 'neutral' },
	done: { label: 'Done', tone: 'success' },
	failed: { label: 'Failed', tone: 'danger' },
	skipped: { label: 'Skipped', tone: 'neutral' },
	cancelled: { label: 'Stopped', tone: 'neutral' }
};

export const triggerLabel: Record<ReviewTrigger, string> = {
	opened: 'PR opened',
	updated: 'PR updated',
	command: '@adudu review'
};

// Reasons written by the review engine; anything unknown falls back to the raw code.
const skipLabels: Record<string, string> = {
	repository_disabled: 'Repository disabled',
	auto_review_off: 'Auto review off',
	draft: 'Draft PR',
	already_reviewed: 'Already reviewed',
	nothing_to_review: 'Nothing to review',
	ignored_title: 'PR title matched an ignored keyword',
	no_model: 'No AI model configured'
};

export const skipLabel = (code: string) => skipLabels[code] ?? code;

/** The one-line note under a status: the error of a failed run, the reason for a skipped one, who stopped a cancelled one. */
export function statusNote(r: Review): string | null {
	if (r.status === 'failed') return r.error;
	if (r.status === 'skipped' && r.skip_reason) return skipLabel(r.skip_reason);
	if (r.status === 'cancelled') return r.cancelled_by ? `Stopped by ${r.cancelled_by}` : 'Stopped';
	if (r.cancel_requested && (r.status === 'queued' || r.status === 'running')) return 'Stopping…';
	return null;
}

export function duration(r: Review): string | null {
	if (!r.started_at || !r.finished_at) return null;
	const secs = Math.max(
		0,
		Math.round((Date.parse(r.finished_at) - Date.parse(r.started_at)) / 1000)
	);
	return secs < 60 ? `${secs}s` : `${Math.floor(secs / 60)}m ${secs % 60}s`;
}

const full = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
const short = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });

export const fullDate = (iso: string) => full.format(new Date(iso));

/** `just now`, `9m ago`, `3h ago`, `2d ago`, then the date. */
export function ago(iso: string, now = Date.now()): string {
	const secs = Math.round((now - Date.parse(iso)) / 1000);
	if (secs < 60) return 'just now';
	if (secs < 3600) return `${Math.floor(secs / 60)}m ago`;
	if (secs < 86_400) return `${Math.floor(secs / 3600)}h ago`;
	if (secs < 7 * 86_400) return `${Math.floor(secs / 86_400)}d ago`;
	return short.format(new Date(iso));
}

const compactFormat = new Intl.NumberFormat(undefined, {
	notation: 'compact',
	maximumFractionDigits: 1
});

export const compact = (n: number) => compactFormat.format(n);
export const count = (n: number) => n.toLocaleString();

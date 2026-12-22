// The Settings page's form model: API shape, form shape, conversions and client validation.
import { api } from '#lib/api.js';

export type ReviewMode = 'generalist' | 'specialists';
export type CuratorEffort = 'low' | 'medium' | 'high';
export type ReasoningMode = 'default' | 'custom' | 'unlimited';

export const reviewModeLabels: Record<ReviewMode, string> = {
	generalist: 'Generalist — balanced single-pass review',
	specialists: 'Specialists — parallel Bug, Security & Performance'
};
export const curatorEffortLabels: Record<CuratorEffort, string> = {
	low: 'Low',
	medium: 'Medium',
	high: 'High'
};

/** `GET` / `PUT /api/v1/settings`. */
export type Settings = {
	default_provider_id: string | null;
	review_mode: ReviewMode;
	max_files_per_review: number;
	max_patch_lines_per_file: number;
	small_pr_max_lines: number;
	max_review_input_tokens: number;
	/** `null` = Default, `0` = Unlimited, otherwise a custom limit. */
	reasoning_max_tokens: number | null;
	ignore_paths: string[];
	ignore_paths_is_default: boolean;
	ignored_title_keywords: string[];
	max_thread_replies: number;
	max_validate_threads: number;
	max_learned_per_pr: number;
	curator_effort: CuratorEffort;
	requirements_context: boolean;
};

/** Number inputs bind `null` while empty. */
type Num = number | null;

export type SettingsForm = {
	/** '' = no default provider. */
	providerId: string;
	reviewMode: ReviewMode;
	maxFiles: Num;
	maxPatchLines: Num;
	smallPrMaxLines: Num;
	maxInputTokens: Num;
	reasoningMode: ReasoningMode;
	/** Used only in `custom` mode; kept while another mode is selected. */
	reasoningMaxTokens: Num;
	/** The ignore list as edited: one glob per line. */
	ignoreText: string;
	keywords: string[];
	maxThreadReplies: Num;
	maxValidateThreads: Num;
	maxLearnedPerPr: Num;
	curatorEffort: CuratorEffort;
	requirementsContext: boolean;
};

export type SettingsErrors = Partial<Record<keyof SettingsForm, string>>;

export type NumberKey = {
	[K in keyof SettingsForm]: SettingsForm[K] extends Num ? K : never;
}[keyof SettingsForm];

export type NumberSpec = { id: string; label: string; min: number; max: number; unit: string };

/** Ranges match the server's validation (docs/SPEC.md, `settings`). Order = page order. */
export const numberFields: Record<NumberKey, NumberSpec> = {
	maxFiles: { id: 's-files', label: 'Max files per review', min: 1, max: 500, unit: 'files' },
	maxPatchLines: {
		id: 's-lines',
		label: 'Max patch lines per file',
		min: 1,
		max: 100_000,
		unit: 'lines'
	},
	smallPrMaxLines: {
		id: 's-small',
		label: 'Small PR threshold',
		min: 0,
		max: 10_000,
		unit: 'lines'
	},
	maxInputTokens: {
		id: 's-tokens',
		label: 'Max input tokens per review',
		min: 0,
		max: 100_000_000,
		unit: 'tokens'
	},
	reasoningMaxTokens: {
		id: 's-reasoning',
		label: 'Custom limit',
		min: 1024,
		max: 200_000,
		unit: 'tokens'
	},
	maxThreadReplies: {
		id: 's-thread-replies',
		label: 'Max replies per thread',
		min: 0,
		max: 100,
		unit: 'replies'
	},
	maxValidateThreads: {
		id: 's-validate-threads',
		label: 'Max threads validated per push',
		min: 0,
		max: 100,
		unit: 'threads'
	},
	maxLearnedPerPr: {
		id: 's-learned-pr',
		label: 'Max learned memories per PR',
		min: 1,
		max: 50,
		unit: 'memories'
	}
};

/** DOM id of the field that shows each error, for focusing the first one. */
export const errorTargets: Partial<Record<keyof SettingsForm, string>> = {
	...Object.fromEntries(Object.entries(numberFields).map(([k, f]) => [k, f.id])),
	ignoreText: 'sec-exclusions'
};

export const settingsSections = [
	{ id: 'sec-general', label: 'General' },
	{ id: 'sec-limits', label: 'Limits & Budgets' },
	{ id: 'sec-exclusions', label: 'Exclusions & Filters' },
	{ id: 'sec-threads', label: 'Threads & Learning' }
] as const;

/** One entry per line: trimmed, empties and duplicates dropped (the server does the same). */
export function lines(text: string): string[] {
	return [
		...new Set(
			text
				.split(/\r?\n/)
				.map((l) => l.trim())
				.filter(Boolean)
		)
	];
}

const sameList = (a: readonly string[], b: readonly string[]) =>
	a.length === b.length && a.every((v, i) => v === b[i]);

export function toForm(s: Settings): SettingsForm {
	return {
		providerId: s.default_provider_id ?? '',
		reviewMode: s.review_mode,
		maxFiles: s.max_files_per_review,
		maxPatchLines: s.max_patch_lines_per_file,
		smallPrMaxLines: s.small_pr_max_lines,
		maxInputTokens: s.max_review_input_tokens,
		reasoningMode:
			s.reasoning_max_tokens === null
				? 'default'
				: s.reasoning_max_tokens === 0
					? 'unlimited'
					: 'custom',
		reasoningMaxTokens: s.reasoning_max_tokens || null,
		ignoreText: s.ignore_paths.join('\n'),
		keywords: [...s.ignored_title_keywords],
		maxThreadReplies: s.max_thread_replies,
		maxValidateThreads: s.max_validate_threads,
		maxLearnedPerPr: s.max_learned_per_pr,
		curatorEffort: s.curator_effort,
		requirementsContext: s.requirements_context
	};
}

/** The ignore list differs from the saved one (ignoring blank lines and duplicates). */
export function ignoreChanged(form: SettingsForm, saved: Settings): boolean {
	return !sameList(lines(form.ignoreText), saved.ignore_paths);
}

export function isDirty(form: SettingsForm, saved: Settings): boolean {
	const base = toForm(saved);
	return (
		ignoreChanged(form, saved) ||
		!sameList(form.keywords, base.keywords) ||
		(Object.keys(base) as (keyof SettingsForm)[]).some(
			(k) =>
				k !== 'ignoreText' &&
				k !== 'keywords' &&
				// A number kept from an unselected Custom mode is not an edit.
				(k !== 'reasoningMaxTokens' || form.reasoningMode === 'custom') &&
				form[k] !== base[k]
		)
	);
}

/** Per-field errors for out-of-range or non-integer numbers; empty when valid. */
export function validate(form: SettingsForm): SettingsErrors {
	const errors: SettingsErrors = {};
	for (const [key, spec] of Object.entries(numberFields) as [NumberKey, NumberSpec][]) {
		if (key === 'reasoningMaxTokens' && form.reasoningMode !== 'custom') continue;
		const v = form[key];
		if (v === null || !Number.isInteger(v)) errors[key] = 'Enter a whole number.';
		else if (v < spec.min || v > spec.max)
			errors[key] =
				`Must be between ${spec.min.toLocaleString('en-US')} and ${spec.max.toLocaleString('en-US')}.`;
	}
	return errors;
}

/** The `PUT /settings` body. Call only after `validate` returned no errors. */
export function toPayload(form: SettingsForm, saved: Settings) {
	return {
		default_provider_id: form.providerId || null,
		review_mode: form.reviewMode,
		max_files_per_review: form.maxFiles,
		max_patch_lines_per_file: form.maxPatchLines,
		small_pr_max_lines: form.smallPrMaxLines,
		max_review_input_tokens: form.maxInputTokens,
		reasoning_max_tokens:
			form.reasoningMode === 'default'
				? null
				: form.reasoningMode === 'unlimited'
					? 0
					: form.reasoningMaxTokens,
		max_thread_replies: form.maxThreadReplies,
		max_validate_threads: form.maxValidateThreads,
		max_learned_per_pr: form.maxLearnedPerPr,
		curator_effort: form.curatorEffort,
		requirements_context: form.requirementsContext,
		// Omitted unless edited, so saving other settings never pins the defaults.
		...(ignoreChanged(form, saved) ? { ignore_paths: lines(form.ignoreText) } : {}),
		ignored_title_keywords: form.keywords
	};
}

/**
 * Changes a few settings without the form: `PUT /settings` requires the default provider and the
 * two limits, so the current ones are fetched and sent back alongside `patch`.
 */
export async function putSettings(patch: Record<string, unknown>): Promise<Settings> {
	const current = await api<Settings>('GET', '/settings');
	return api<Settings>('PUT', '/settings', {
		default_provider_id: current.default_provider_id,
		max_files_per_review: current.max_files_per_review,
		max_patch_lines_per_file: current.max_patch_lines_per_file,
		...patch
	});
}

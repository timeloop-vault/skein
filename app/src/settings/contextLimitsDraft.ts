// The per-agent context limits draft (#1063): pure. There is no Save button;
// each row keeps its last valid rule, and that is what gets written.

import {
	type ContextLimitRule,
	limitError,
	patternError,
	ruleError,
	toRule,
} from "../contextLimits.ts";
import { parseTokenCount, thresholdDisplay } from "../contextSize.ts";

export interface LimitRow {
	id: number;
	/** The last valid rule of the row; null = a new row never valid. */
	saved: ContextLimitRule | null;
	pattern: string;
	/** What the user typed: "150k", "150000". */
	limit: string;
	body: string;
	/** Fields that were committed, so their errors show. */
	touched: { pattern: boolean; limit: boolean };
}

export interface LimitsDraft {
	rows: readonly LimitRow[];
	/** The one row being edited. */
	openId: number | null;
	nextId: number;
}

export type TouchedField = "pattern" | "limit" | "all";

const UNTOUCHED = { pattern: false, limit: false } as const;

/** The row showing its saved rule, untouched. */
const shown = (id: number, saved: ContextLimitRule): LimitRow => ({
	id,
	saved,
	pattern: saved.pattern,
	limit: thresholdDisplay(saved.limit),
	body: saved.body ?? "",
	touched: UNTOUCHED,
});

/** The rule the row's text stands for, or null while it is invalid. */
const typedRule = (row: LimitRow): ContextLimitRule | null => {
	const limit = parseTokenCount(row.limit);
	if (ruleError({ pattern: row.pattern, limit }) !== null || typeof limit !== "number") return null;
	return toRule(row.pattern, limit, row.body);
};

/** Structural equality; a missing and a null `body` are the same. */
export const sameRules = (
	a: readonly ContextLimitRule[],
	b: readonly ContextLimitRule[],
): boolean =>
	a.length === b.length &&
	a.every((rule, i) => {
		const other = b[i];
		return (
			other !== undefined &&
			rule.pattern === other.pattern &&
			rule.limit === other.limit &&
			(rule.body ?? null) === (other.body ?? null)
		);
	});

/** Whether the draft's rules still have to be written. `lastRequested` null =
 *  the last write failed, so anything is worth sending again. Compared with what
 *  was last asked for, not with what is stored: A, B, A with the first write in
 *  flight must write A again. */
export const needsWrite = (
	rules: readonly ContextLimitRule[],
	lastRequested: readonly ContextLimitRule[] | null,
): boolean => lastRequested === null || !sameRules(rules, lastRequested);

/** Whether the stored rules replace the draft: only when they differ and no
 *  write of ours is in flight or failed, so our own echo keeps the open row. */
export const shouldAdopt = (
	stored: readonly ContextLimitRule[],
	draft: LimitsDraft,
	busy: boolean,
	failed: boolean,
): boolean => !busy && !failed && !sameRules(stored, rulesOf(draft));

/** A failed write no longer matters once nothing is in flight and the stored
 *  rules are the draft's: a later write carried them, or the edit was undone. */
export const errorResolved = (
	stored: readonly ContextLimitRule[],
	draft: LimitsDraft,
	busy: boolean,
): boolean => !busy && sameRules(stored, rulesOf(draft));

const replaceRow = (draft: LimitsDraft, next: LimitRow): LimitsDraft => ({
	...draft,
	rows: draft.rows.map((r) => (r.id === next.id ? next : r)),
});

export const fromRules = (rules: readonly ContextLimitRule[]): LimitsDraft => ({
	rows: rules.map((rule, id) => shown(id, rule)),
	openId: null,
	nextId: rules.length,
});

/** What gets written: the saved rules in row order (first match wins). */
export const rulesOf = (draft: LimitsDraft): ContextLimitRule[] =>
	draft.rows.flatMap((r) => (r.saved === null ? [] : [r.saved]));

/** Text only; `saved` changes on commit or close. */
export const editRow = (
	draft: LimitsDraft,
	id: number,
	patch: Partial<Pick<LimitRow, "pattern" | "limit" | "body">>,
): LimitsDraft => {
	const row = draft.rows.find((r) => r.id === id);
	if (row === undefined) return draft;
	const next = { ...row, ...patch };
	if (next.pattern === row.pattern && next.limit === row.limit && next.body === row.body) {
		return draft;
	}
	return replaceRow(draft, next);
};

/** Field blur, Enter or a list action. An invalid row keeps its `saved`. */
export const commitRow = (
	draft: LimitsDraft,
	id: number,
	touchedField: TouchedField = "all",
): LimitsDraft => {
	const row = draft.rows.find((r) => r.id === id);
	if (row === undefined) return draft;
	const touched = {
		pattern: row.touched.pattern || touchedField !== "limit",
		limit: row.touched.limit || touchedField !== "pattern",
	};
	const rule = typedRule(row);
	const changed = rule !== null && (row.saved === null || !sameRules([row.saved], [rule]));
	if (!changed && touched.pattern === row.touched.pattern && touched.limit === row.touched.limit) {
		return draft;
	}
	return replaceRow(draft, { ...row, touched, saved: changed ? rule : row.saved });
};

/** Commit the open row if valid, else drop its invalid text (and the row, if it
 *  never was valid). */
export const closeRow = (draft: LimitsDraft): LimitsDraft => {
	if (draft.openId === null) return draft;
	const rows = draft.rows.flatMap((r) => {
		if (r.id !== draft.openId) return [r];
		const saved = typedRule(r) ?? r.saved;
		return saved === null ? [] : [shown(r.id, saved)];
	});
	return { ...draft, rows, openId: null };
};

export const openRow = (draft: LimitsDraft, id: number): LimitsDraft => {
	if (draft.openId === id || !draft.rows.some((r) => r.id === id)) return draft;
	return { ...closeRow(draft), openId: id };
};

export const addRow = (draft: LimitsDraft): LimitsDraft => {
	const closed = closeRow(draft);
	const id = closed.nextId;
	const row: LimitRow = {
		id,
		saved: null,
		pattern: "",
		limit: "",
		body: "",
		touched: UNTOUCHED,
	};
	return { rows: [...closed.rows, row], openId: id, nextId: id + 1 };
};

export const moveRow = (draft: LimitsDraft, id: number, delta: -1 | 1): LimitsDraft => {
	const i = draft.rows.findIndex((r) => r.id === id);
	const j = i + delta;
	const row = draft.rows[i];
	const other = draft.rows[j];
	if (row === undefined || other === undefined) return draft;
	const rows = [...draft.rows];
	rows[i] = other;
	rows[j] = row;
	return { ...draft, rows };
};

export const removeRow = (draft: LimitsDraft, id: number): LimitsDraft => {
	if (!draft.rows.some((r) => r.id === id)) return draft;
	return {
		...draft,
		rows: draft.rows.filter((r) => r.id !== id),
		openId: draft.openId === id ? null : draft.openId,
	};
};

/** Errors for the touched fields only. */
export const fieldErrors = (row: LimitRow): { pattern: string | null; limit: string | null } => ({
	pattern: row.touched.pattern ? patternError(row.pattern) : null,
	limit: row.touched.limit ? limitError(parseTokenCount(row.limit)) : null,
});

// Which model a harness used on its last turn, as far as Skein can honestly
// say (#342). The source is the daemon's `db_harness_context_sizes` rows: an
// observation of a finished turn, never written back to the harness record.
// Pure helpers only; the store is useHarnessContextSizes.ts.

import type { ContextSizeRow } from "./contextSize.ts";
import { type DaemonId, type HarnessKey, harnessKey } from "./daemonKeys.ts";

export interface ObservedModel {
	/** The full id the turn reported. */
	model: string;
	/** The daemon's display name for it; never derived here. */
	short: string;
}

export interface ModelLabel {
	value: string;
	note: string;
	/** The one sentence saying how much the label knows. */
	title: string;
}

export const modelLabel = (seen: ObservedModel | undefined): ModelLabel | null =>
	seen
		? {
				value: seen.short,
				note: "last turn",
				title: `The last turn used ${seen.model}; the model may have changed since.`,
			}
		: null;

/** "opus 4.7 · last turn". */
export const modelText = (l: ModelLabel): string => `${l.value} · ${l.note}`;

/** Fold one response's models into the per-harness state, under the same
 *  newest-request and tracked guards as `applyResponse`. A row with a model
 *  sets it and a row without one clears it. No row keeps the previous model:
 *  a zero-usage error turn yields none and must not blank the label. Returns
 *  `state` itself when nothing changed. */
export function applyModels(
	daemon: DaemonId,
	state: ReadonlyMap<HarnessKey, ObservedModel>,
	latest: ReadonlyMap<HarnessKey, number>,
	issued: ReadonlyMap<HarnessKey, number>,
	tracked: ReadonlySet<HarnessKey>,
	rows: readonly ContextSizeRow[],
): ReadonlyMap<HarnessKey, ObservedModel> {
	const byHarness = new Map(
		rows.filter((r) => r.harnessId !== "").map((r) => [harnessKey(daemon, r.harnessId), r]),
	);
	let next: Map<HarnessKey, ObservedModel> | undefined;
	for (const [key, seq] of issued) {
		if (latest.get(key) !== seq || !tracked.has(key)) continue;
		const row = byHarness.get(key);
		if (!row) continue;
		const prev = state.get(key);
		if (!row.model) {
			if (!prev) continue;
			next ??= new Map(state);
			next.delete(key);
			continue;
		}
		const short = row.modelShort || row.model;
		if (prev?.model === row.model && prev.short === short) continue;
		next ??= new Map(state);
		next.set(key, { model: row.model, short });
	}
	return next ?? state;
}

/** What changed between two snapshots of harness session ids ("" = none yet).
 *  `refetch`: already-known harnesses whose id differs. `stale`: those that
 *  left a session, so the model seen there no longer applies. */
export function sessionChanges(
	prev: ReadonlyMap<HarnessKey, string>,
	next: ReadonlyMap<HarnessKey, string>,
): { refetch: HarnessKey[]; stale: HarnessKey[] } {
	const refetch: HarnessKey[] = [];
	const stale: HarnessKey[] = [];
	for (const [key, sessionId] of next) {
		const before = prev.get(key);
		if (before === undefined || before === sessionId) continue;
		refetch.push(key);
		if (before !== "") stale.push(key);
	}
	return { refetch, stale };
}

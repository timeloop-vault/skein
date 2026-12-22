// User-defined ("custom") nudges (#883): the pure model.
//
// A custom nudge is a label plus a body the user writes in Settings. This
// module is the data side only — parse a stored blob tolerantly, edit a
// list immutably, and project it into `NudgeDef`s the existing registry
// consumers understand. `prefs.ts` persists it, `customNudgeStore.ts`
// makes it reactive; neither is imported here, so it tests with no DOM.
//
// Every edit returns the SAME array when nothing changes, so the store can
// skip a write and a re-render.

import type { NudgeDef } from "./nudgeRegistry.ts";

export interface CustomNudge {
	/// Stable identity, never shown. The `NudgeDef` id is this behind
	/// `CUSTOM_NUDGE_ID_PREFIX`.
	id: string;
	label: string;
	body: string;
}

export interface StoredCustomNudges {
	version: 1;
	nudges: CustomNudge[];
}

/// Prefix of a custom nudge's `NudgeDef.id`; no built-in id has it, so a
/// custom id never collides with one or with an override-map entry.
export const CUSTOM_NUDGE_ID_PREFIX = "custom:";

const isRecord = (v: unknown): v is Record<string, unknown> =>
	typeof v === "object" && v !== null && !Array.isArray(v);

/// Read a stored blob. Tolerant by design: anything unusable degrades to
/// fewer nudges, never a throw. Unknown fields are ignored, and a future
/// `version` is read best-effort under the same rules.
export function parseCustomNudges(raw: unknown): CustomNudge[] {
	if (!isRecord(raw)) return [];
	const list = raw.nudges;
	if (!Array.isArray(list)) return [];
	const seen = new Set<string>();
	const out: CustomNudge[] = [];
	for (const entry of list as unknown[]) {
		if (!isRecord(entry)) continue;
		const { id, label, body } = entry;
		if (typeof id !== "string" || id === "") continue;
		if (typeof label !== "string" || typeof body !== "string") continue;
		if (seen.has(id)) continue;
		seen.add(id);
		out.push({ id, label, body });
	}
	return out;
}

export function serializeCustomNudges(list: readonly CustomNudge[]): StoredCustomNudges {
	return {
		version: 1,
		nudges: list.map(({ id, label, body }) => ({ id, label, body })),
	};
}

/// Append `nudge`. A nudge whose id is already present changes nothing.
export function addCustomNudge(list: CustomNudge[], nudge: CustomNudge): CustomNudge[] {
	if (list.some((n) => n.id === nudge.id)) return list;
	return [...list, nudge];
}

export function updateCustomNudge(
	list: CustomNudge[],
	id: string,
	patch: Partial<Pick<CustomNudge, "label" | "body">>,
): CustomNudge[] {
	const i = list.findIndex((n) => n.id === id);
	const cur = list[i];
	if (cur === undefined) return list;
	const label = patch.label ?? cur.label;
	const body = patch.body ?? cur.body;
	if (label === cur.label && body === cur.body) return list;
	return list.map((n, j) => (j === i ? { ...n, label, body } : n));
}

export function removeCustomNudge(list: CustomNudge[], id: string): CustomNudge[] {
	if (!list.some((n) => n.id === id)) return list;
	return list.filter((n) => n.id !== id);
}

/// Move one place up (-1) or down (+1); at an end it is a no-op.
export function moveCustomNudge(list: CustomNudge[], id: string, delta: -1 | 1): CustomNudge[] {
	const from = list.findIndex((n) => n.id === id);
	const to = from + delta;
	if (from < 0 || to < 0 || to >= list.length) return list;
	const next = [...list];
	const a = next[from];
	const b = next[to];
	if (a === undefined || b === undefined) return list;
	next[from] = b;
	next[to] = a;
	return next;
}

/// The actions-scope defs for the nudges that are usable: label AND body
/// non-blank. The body is passed through verbatim, the label trimmed.
export function customNudgeDefs(list: readonly CustomNudge[]): NudgeDef[] {
	const defs: NudgeDef[] = [];
	for (const n of list) {
		const label = n.label.trim();
		if (label === "" || n.body.trim() === "") continue;
		defs.push({
			id: `${CUSTOM_NUDGE_ID_PREFIX}${n.id}`,
			label,
			description: "Your own prompt, from Settings → Prompt library.",
			defaultBody: n.body,
			scope: "actions",
		});
	}
	return defs;
}

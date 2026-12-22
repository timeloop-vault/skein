// The Prompt library's row model (#1062): pure, so it tests with no DOM.

import type { CustomNudge } from "../../customNudges.ts";
import {
	isOverridden,
	type NudgeDef,
	type NudgeOverrides,
	nudgeBody,
} from "../../nudgeRegistry.ts";

/// Longer than any row can show; CSS cuts the line to the row's width.
const PREVIEW_MAX = 240;

export type PromptRowModel = {
	/// Unique across both kinds: the React key and the open-row id.
	key: string;
	title: string;
	preview: string;
} & (
	| { kind: "builtin"; def: NudgeDef; body: string; edited: boolean }
	| { kind: "custom"; nudge: CustomNudge; first: boolean; last: boolean }
);

/// The page is the Prompt library: show "Land", not the registry's "Nudge: land".
export function builtInTitle(label: string): string {
	return label.replace(/^Nudge:\s*/, "").replace(/^./, (c) => c.toUpperCase());
}

export function customTitle(label: string): string {
	return label.trim() || "Untitled";
}

/// The body as one bounded line.
export function promptPreview(body: string): string {
	const line = body.replace(/\s+/g, " ").trim();
	return line === "" ? "No text yet" : line.slice(0, PREVIEW_MAX);
}

export function customKey(id: string): string {
	return `custom:${id}`;
}

/// The built-ins in the order given, then the custom prompts in stored order.
export function promptRows(
	defs: readonly NudgeDef[],
	overrides: NudgeOverrides,
	custom: readonly CustomNudge[],
): PromptRowModel[] {
	return [
		...defs.map((def): PromptRowModel => {
			const body = nudgeBody(def, overrides);
			return {
				kind: "builtin",
				key: def.id,
				title: builtInTitle(def.label),
				preview: promptPreview(body),
				def,
				body,
				edited: isOverridden(def, overrides),
			};
		}),
		...custom.map(
			(nudge, i): PromptRowModel => ({
				kind: "custom",
				key: customKey(nudge.id),
				title: customTitle(nudge.label),
				preview: promptPreview(nudge.body),
				nudge,
				first: i === 0,
				last: i === custom.length - 1,
			}),
		),
	];
}

/// At most one row is open. `selectName` is set for a just-added prompt, whose
/// name field takes focus.
export interface OpenRow {
	key: string | null;
	selectName: boolean;
}

export const NO_OPEN_ROW: OpenRow = { key: null, selectName: false };

export function toggleRow(open: OpenRow, key: string): OpenRow {
	return open.key === key ? NO_OPEN_ROW : { key, selectName: false };
}

export function openAdded(id: string): OpenRow {
	return { key: customKey(id), selectName: true };
}

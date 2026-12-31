// The settings that save on toggle (#1040), as opposed to the Environment
// panel's draft. The daemon's save replaces the whole file, so an instant
// write sends freshly loaded settings plus the one changed field, and the
// panel's draft never owns these fields.

import type { SpawnSettings, SpawnSettingsPayload } from "../types.ts";

export const INSTANT_KEYS = [
	"injectClaudePlugin",
	"injectOpencodeConfig",
	"injectHermesConfig",
	"toolGroups",
	"signoffRequired",
	"projects",
] as const;

export type InstantKey = (typeof INSTANT_KEYS)[number];

export type InstantPatch = Partial<Pick<SpawnSettings, InstantKey>>;

/** `target` with the instant fields taken from `source`; inputs untouched. */
export const copyInstant = (source: SpawnSettings, target: SpawnSettings): SpawnSettings => {
	const next: SpawnSettings = { ...target };
	for (const key of INSTANT_KEYS) {
		if (key in source) {
			(next as unknown as Record<string, unknown>)[key] = source[key];
		} else {
			delete (next as unknown as Record<string, unknown>)[key];
		}
	}
	return next;
};

/** The instant fields alone, comparable as a string. */
export const instantFingerprint = (s: SpawnSettings): string =>
	JSON.stringify(INSTANT_KEYS.map((k) => s[k] ?? null));

/** True when `draft` differs from `baseline` anywhere but the instant fields. */
export const draftDiffers = (draft: SpawnSettings, baseline: SpawnSettings): boolean =>
	JSON.stringify(withoutInstant(draft)) !== JSON.stringify(withoutInstant(baseline));

const withoutInstant = (s: SpawnSettings): unknown => {
	const rest: Record<string, unknown> = { ...s };
	for (const key of INSTANT_KEYS) delete rest[key];
	return Object.fromEntries(Object.entries(rest).sort(([a], [b]) => (a < b ? -1 : 1)));
};

export type InstantWrite = { ok: true; next: SpawnSettings } | { ok: false; error: string };

/** What to save for an instant switch: the loaded settings plus the patch.
 *  Refuses when the file could not be read, so a switch never overwrites it. */
export const buildInstantWrite = (
	loaded: SpawnSettingsPayload,
	make: (current: SpawnSettings) => InstantPatch,
): InstantWrite => {
	if (loaded.degraded !== null) {
		return {
			ok: false,
			error: `Not saved: settings.json could not be read (${loaded.degraded}).`,
		};
	}
	return { ok: true, next: { ...loaded.settings, ...make(loaded.settings) } };
};

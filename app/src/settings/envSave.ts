// What an Environment save takes from the settings file as it is now (#1049),
// never from the draft: the fields other sections save on their own.

import { DEFAULT_CONTEXT_NUDGE } from "../contextNudge.ts";
import { buildInstantWrite, copyInstant, type InstantWrite } from "../spawnEnv/instantSettings.ts";
import type { SpawnSettings, SpawnSettingsPayload } from "../types.ts";

/** `draft` with the instant switches and Context values of the loaded file.
 *  Call it with a load made inside the settings write queue, so a save queued
 *  earlier is already in it. Refuses when the file could not be read, so a
 *  save never overwrites it with defaults. */
export const withFreshSections = (
	loaded: SpawnSettingsPayload,
	draft: SpawnSettings,
): InstantWrite => {
	const checked = buildInstantWrite(loaded, () => ({}));
	if (!checked.ok) return checked;
	const fresh = checked.next;
	return {
		ok: true,
		next: {
			...copyInstant(fresh, draft),
			contextThreshold: fresh.contextThreshold ?? null,
			contextNudge: fresh.contextNudge ?? DEFAULT_CONTEXT_NUDGE,
			contextLimits: fresh.contextLimits ?? [],
		},
	};
};

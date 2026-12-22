// Writes the context-limit settings (#1063) as they are edited, through the
// same read, patch, save chain as the instant switches.

import { useCallback } from "react";
import type { InstantPatch } from "../spawnEnv/instantSettings.ts";
import { useInstantSetting } from "../spawnEnv/useInstantSetting.ts";
import type { SpawnSettings } from "../types.ts";

export type ContextPatch = Partial<
	Pick<SpawnSettings, "contextThreshold" | "contextLimits" | "contextNudge">
>;

export const useContextWrite = (onSave: (next: SpawnSettings) => Promise<void>) => {
	const { write: writeInstant, busy, error } = useInstantSetting(onSave);

	const write = useCallback(
		// `InstantPatch` names only the switch keys, but the save spreads whatever
		// the callback returns over the loaded settings, so the cast is safe.
		(make: (current: SpawnSettings) => ContextPatch): Promise<void> =>
			writeInstant((current) => make(current) as InstantPatch),
		[writeInstant],
	);

	return { write, busy, error };
};

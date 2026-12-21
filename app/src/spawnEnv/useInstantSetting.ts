// Writes one instant switch (#1040): read, patch, save, inside the shared
// write chain, the way ContextThresholdField does.

import { useCallback, useState } from "react";
import { queueSettingsWrite } from "../envProfileStore.ts";
import { useSettingsDaemon, useSettingsInvoke } from "../hosts/settingsDaemon.ts";
import type { SpawnSettings, SpawnSettingsPayload } from "../types.ts";
import { buildInstantWrite, type InstantPatch } from "./instantSettings.ts";

export const useInstantSetting = (onSave: (next: SpawnSettings) => Promise<void>) => {
	const call = useSettingsInvoke();
	const settingsDaemon = useSettingsDaemon();
	const [pending, setPending] = useState(0);
	const [error, setError] = useState<string | null>(null);

	const write = useCallback(
		async (make: (current: SpawnSettings) => InstantPatch): Promise<void> => {
			setError(null);
			setPending((n) => n + 1);
			try {
				await queueSettingsWrite(async () => {
					const loaded = await call<SpawnSettingsPayload>("spawn_settings_load");
					const out = buildInstantWrite(loaded, make);
					if (!out.ok) throw new Error(out.error);
					await onSave(out.next);
				}, settingsDaemon?.daemon ?? null);
			} catch (err) {
				setError(err instanceof Error ? err.message : String(err));
			} finally {
				setPending((n) => n - 1);
			}
		},
		[call, onSave, settingsDaemon],
	);

	return { write, busy: pending > 0, error };
};

// Which daemon a daemon-backed Settings panel talks to (#987). `null` (the
// default, no provider) = the local daemon: the panels then behave exactly as
// before. A provider carries a REMOTE daemon and its loaded settings, so the
// few panel parts that read the local settings mirrors read these instead.

import { invoke } from "@tauri-apps/api/core";
import { createContext, useCallback, useContext } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import type { SpawnSettings } from "../types.ts";
import { withDaemon } from "./remoteSettingsModel.ts";

export interface SettingsDaemon {
	daemon: DaemonId;
	/** The remote daemon's last loaded or saved settings; null until loaded. */
	settings: SpawnSettings | null;
}

export const SettingsDaemonContext = createContext<SettingsDaemon | null>(null);

export const useSettingsDaemon = (): SettingsDaemon | null => useContext(SettingsDaemonContext);

/** `invoke` that names the daemon when the panel is on a remote one. */
export function useSettingsInvoke(): <T>(
	cmd: string,
	args?: Record<string, unknown>,
) => Promise<T> {
	const daemon = useSettingsDaemon()?.daemon ?? null;
	return useCallback(
		<T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, withDaemon(daemon, args)),
		[daemon],
	);
}

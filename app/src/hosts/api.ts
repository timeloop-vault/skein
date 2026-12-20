// Tauri boundary of the Hosts settings (#987): thin invoke wrappers.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { HostView, PairArgs } from "./types.ts";

export const HOSTS_CHANGED_EVENT = "skein://hosts-changed";

export const hostsList = (): Promise<HostView[]> => invoke<HostView[]>("hosts_list");

export const hostsPair = (args: PairArgs): Promise<HostView> =>
	invoke<HostView>("hosts_pair", { ...args });

export const hostsSetEnabled = (daemonId: string, enabled: boolean): Promise<HostView> =>
	invoke<HostView>("hosts_set_enabled", { daemonId, enabled });

export const hostsRemove = (daemonId: string): Promise<void> =>
	invoke<void>("hosts_remove", { daemonId });

export const hostsRetry = (daemonId: string): Promise<void> =>
	invoke<void>("hosts_retry", { daemonId });

/** Calls `cb` on every hosts-changed event. Returns the unlisten function. */
export const listenHostsChanged = (cb: () => void): Promise<() => void> =>
	listen(HOSTS_CHANGED_EVENT, () => cb());

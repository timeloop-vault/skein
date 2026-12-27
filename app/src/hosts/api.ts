// Tauri boundary of the Hosts settings (#987): thin invoke wrappers.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { DeviceList, HostView, PairArgs, PeerList, PeersSetRoomsArgs } from "./types.ts";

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

export const hostsSetLinked = (daemonId: string, linked: boolean): Promise<HostView> =>
	invoke<HostView>("hosts_set_linked", { daemonId, linked });

/** `daemon` omitted means the local daemon. Rejects with a string. */
export const peersList = (daemon?: string): Promise<PeerList> =>
	invoke<PeerList>("peers_list", daemon === undefined ? {} : { daemon });

/** Rejects with a string. */
export const peersSetRooms = (args: PeersSetRoomsArgs): Promise<void> =>
	invoke<void>("peers_set_rooms", { ...args });

export const devicesList = (daemon: string): Promise<DeviceList> =>
	invoke<DeviceList>("devices_list", { daemon });

export const devicesRevoke = (daemon: string, deviceId: string): Promise<void> =>
	invoke<void>("devices_revoke", { daemon, deviceId });

/** Calls `cb` on every hosts-changed event. Returns the unlisten function. */
export const listenHostsChanged = (cb: () => void): Promise<() => void> =>
	listen(HOSTS_CHANGED_EVENT, () => cb());

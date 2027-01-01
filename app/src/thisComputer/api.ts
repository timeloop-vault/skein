// Tauri boundary of "this computer accepts connections" (#1210): thin invoke
// wrappers, all for the local daemon (no `daemon` argument). They reject with a
// string code.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isLocalDaemonEvent, localDaemonId } from "../localDaemon.ts";
import type {
	AcceptChange,
	AcceptLocalInfo,
	AcceptStatus,
	DevicePaired,
	OpenPairing,
} from "./types.ts";

export const ACCEPT_CHANGED_EVENT = "skein://accept-changed";
export const DEVICE_PAIRED_EVENT = "skein://device-paired";

export const acceptStatus = (): Promise<AcceptStatus> => invoke<AcceptStatus>("accept_status");

export const acceptSet = (change: AcceptChange): Promise<AcceptStatus> =>
	invoke<AcceptStatus>("accept_set", { ...change });

export const acceptLocalInfo = (): Promise<AcceptLocalInfo> =>
	invoke<AcceptLocalInfo>("accept_local_info");

export const devicesOpenPairing = (): Promise<OpenPairing> =>
	invoke<OpenPairing>("devices_open_pairing");

type Forwarded<T> = T & { daemon?: string };

/** An event of this computer's daemon only. Returns the unlisten function. */
const listenLocal = <T>(event: string, cb: (payload: T) => void): Promise<() => void> =>
	listen<Forwarded<T>>(event, (e) => {
		if (isLocalDaemonEvent(e.payload.daemon, localDaemonId())) cb(e.payload);
	});

export const listenAcceptChanged = (cb: () => void): Promise<() => void> =>
	listenLocal(ACCEPT_CHANGED_EVENT, () => cb());

export const listenDevicePaired = (cb: (p: DevicePaired) => void): Promise<() => void> =>
	listenLocal<DevicePaired>(DEVICE_PAIRED_EVENT, cb);

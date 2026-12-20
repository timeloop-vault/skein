// The one rule for "this room has no daemon to talk to" (#989, D6): a room of
// a remote host that is not connected is a cached stub. No command and no
// read (sign-off included) may be made for it. Pure.

import { type DaemonId, type RoomKey, splitRoomKey } from "../daemonKeys.ts";
import type { HostPresence } from "./hostPresence.ts";

/** How a daemon's rooms are shown; null = the local daemon (never offline here). */
export type HostPresenceOf = (daemon: DaemonId) => HostPresence | null;

export function isOfflineDaemon(daemon: DaemonId, presenceOf: HostPresenceOf): boolean {
	const p = presenceOf(daemon);
	return p !== null && p.kind !== "live";
}

/** The same rule for a bare room key (a sender that only holds the key). */
export function isOfflineRoomKey(key: RoomKey, presenceOf: HostPresenceOf): boolean {
	return isOfflineDaemon(splitRoomKey(key).daemon, presenceOf);
}

export function isOfflineRoom(room: { daemon: DaemonId }, presenceOf: HostPresenceOf): boolean {
	return isOfflineDaemon(room.daemon, presenceOf);
}

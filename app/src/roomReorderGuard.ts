// Refuses a drag reorder that would reach a host with no connection (#989):
// the stub rooms of an offline host are display only, and a command to it
// could only fail (or, worse, send a stub-derived order). Pure.

import type { DaemonId } from "./daemonKeys.ts";
import { type HostPresenceOf, isOfflineDaemon } from "./hosts/offlineRoom.ts";

export function liveRoomOrder(
	order: { daemon: DaemonId; roomIds: string[] } | null,
	fromDaemon: DaemonId | null,
	presenceOf: HostPresenceOf,
): { daemon: DaemonId; roomIds: string[] } | null {
	if (order === null) return null;
	if (isOfflineDaemon(order.daemon, presenceOf)) return null;
	if (fromDaemon !== null && isOfflineDaemon(fromDaemon, presenceOf)) return null;
	return order;
}

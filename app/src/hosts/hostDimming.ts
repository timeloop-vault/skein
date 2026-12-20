// What a room of a remote host shows while that host is not connected (#989,
// D6): a dimmed tab, a host card in place of the harness column, an empty
// right pane. Pure: the React side only reads these answers.

import type { DaemonId } from "../daemonKeys.ts";
import type { HostCard, HostPresence } from "./hostPresence.ts";

export type PresenceOf = (daemon: DaemonId) => HostPresence | null;

/** The card for a room whose host is not connected, else null (the local
 *  daemon, a live host, a hidden one). A stub room has no folder to judge,
 *  so callers check this before any folder or repo gate. */
export function hostCardOf(room: { daemon: DaemonId }, presenceOf: PresenceOf): HostCard | null {
	const p = presenceOf(room.daemon);
	return p !== null && p.kind === "dimmed" ? p.card : null;
}

export type RoomSlots = { left: "hostCard"; right: "empty" } | { left: "normal"; right: "normal" };

/** Which content a room's two panes get. */
export function roomSlots(card: HostCard | null): RoomSlots {
	return card === null ? { left: "normal", right: "normal" } : { left: "hostCard", right: "empty" };
}

/** A dimmed tab's tooltip, or null when the tab is not dimmed. */
export function tabDimming(
	room: { daemon: DaemonId },
	presenceOf: PresenceOf,
	hostName: (daemon: DaemonId) => string,
): { title: string } | null {
	const card = hostCardOf(room, presenceOf);
	return card === null ? null : { title: `${hostName(room.daemon)}: ${card.title}` };
}

/** A group tab is dimmed only when every room it holds is. */
export function groupDimming(
	rooms: readonly { daemon: DaemonId }[],
	presenceOf: PresenceOf,
	hostName: (daemon: DaemonId) => string,
): { title: string } | null {
	if (rooms.length === 0) return null;
	const first = rooms[0];
	if (first === undefined) return null;
	if (rooms.some((r) => hostCardOf(r, presenceOf) === null)) return null;
	return tabDimming(first, presenceOf, hostName);
}

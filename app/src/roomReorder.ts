// The room-strip drag reorder as pure functions (#758 batch 2, keyed in
// #986): exactly the decision `reorderRoom` in useRoomStripNav.ts makes. An
// invalid or no-op drop returns the SAME array reference.

import { type DaemonId, type RoomKey, splitRoomKey } from "./daemonKeys.ts";
import {
	buildStrip,
	resolveRowDrop,
	resolveTopDrop,
	segmentId,
	segmentOfRoom,
} from "./roomGroups.ts";
import type { Room } from "./types.ts";

/// `fromKey` is a room key, or (a group tab has no room behind it) a
/// `segmentId`. `targetKey` is the room key the drop landed on. A drop
/// across two daemons is a no-op: order is per daemon.
export function reorderedRooms(
	rooms: Room[],
	fromKey: string,
	targetKey: RoomKey,
	side: "before" | "after",
	ungrouped: ReadonlySet<RoomKey>,
): Room[] {
	if (fromKey === targetKey) return rooms;
	const segments = buildStrip(rooms, ungrouped);
	const dragSeg = segmentOfRoom(segments, fromKey as RoomKey);
	const dragIsMember =
		dragSeg?.kind === "group" && dragSeg.lead?.key !== fromKey
			? dragSeg.members.some((m) => m.key === fromKey)
			: false;
	if (dragIsMember) return resolveRowDrop(rooms, fromKey as RoomKey, targetKey, side);
	const dragSegId = dragSeg ? segmentId(dragSeg) : fromKey;
	const targetSeg = segmentOfRoom(segments, targetKey);
	const targetSegId = targetSeg ? segmentId(targetSeg) : targetKey;
	return resolveTopDrop(rooms, dragSegId, targetSegId, side, ungrouped);
}

/// What `reorderRoom` sends: the dragged room's daemon and that daemon's
/// bare room ids in their new order, or `null` for a refused or no-op drop.
/// A group-tab drag (`fromKey` a `segmentId`) names its daemon through the
/// group's own rooms.
export function daemonRoomOrder(
	rooms: Room[],
	fromKey: string,
	targetKey: RoomKey,
	side: "before" | "after",
	ungrouped: ReadonlySet<RoomKey>,
): { daemon: DaemonId; roomIds: string[] } | null {
	const next = reorderedRooms(rooms, fromKey, targetKey, side, ungrouped);
	if (next === rooms) return null;
	const daemon = splitRoomKey(targetKey).daemon;
	return { daemon, roomIds: next.filter((r) => r.daemon === daemon).map((r) => r.id) };
}

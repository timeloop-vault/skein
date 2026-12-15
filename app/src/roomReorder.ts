// The room-strip drag reorder as a pure function (#758 batch 2): exactly the
// decision `reorderRoom` in useRoomStripNav.ts makes inside its `setRooms`
// updater. An invalid or no-op drop returns the SAME array reference.

import {
	buildStrip,
	resolveRowDrop,
	resolveTopDrop,
	segmentId,
	segmentOfRoom,
} from "./roomGroups.ts";
import type { Room } from "./types.ts";

export function reorderedRooms(
	rooms: Room[],
	fromId: string,
	targetId: string,
	side: "before" | "after",
	ungrouped: ReadonlySet<string>,
): Room[] {
	if (fromId === targetId) return rooms;
	const segments = buildStrip(rooms, ungrouped);
	const dragSeg = segmentOfRoom(segments, fromId);
	const dragIsMember =
		dragSeg?.kind === "group" && dragSeg.lead?.id !== fromId
			? dragSeg.members.some((m) => m.id === fromId)
			: false;
	if (dragIsMember) return resolveRowDrop(rooms, fromId, targetId, side);
	const dragSegId = dragSeg ? segmentId(dragSeg) : fromId;
	const targetSeg = segmentOfRoom(segments, targetId);
	const targetSegId = targetSeg ? segmentId(targetSeg) : targetId;
	return resolveTopDrop(rooms, dragSegId, targetSegId, side, ungrouped);
}

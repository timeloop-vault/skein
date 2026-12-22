// #767: which room Skein opens on after a relaunch. The room that was
// active when last used wins, unless it is gone, archived or gated
// (missing folder / repo mismatch); then it is the first open room.
// The same rule selects a room when rooms first arrive with nothing
// selected (#1026).

import type { RoomKey } from "./daemonKeys.ts";
import { gatedRooms } from "./roomGate.ts";
import type { Room } from "./types.ts";

/** `pickBootRoom` with the gated set read from the rooms themselves. */
export function pickRoom(rooms: readonly Room[], remembered: RoomKey | null): RoomKey | undefined {
	const { missing, mismatched } = gatedRooms(rooms);
	return pickBootRoom(rooms, remembered, new Set([...missing, ...mismatched]));
}

export function pickBootRoom(
	rooms: readonly Room[],
	remembered: RoomKey | null,
	gated: ReadonlySet<RoomKey>,
): RoomKey | undefined {
	if (remembered !== null) {
		const hit = rooms.find((r) => r.key === remembered && !r.archived && !gated.has(r.key));
		if (hit) return hit.key;
	}
	return rooms.find((r) => !r.archived)?.key;
}

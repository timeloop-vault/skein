// #767: which room Skein opens on after a relaunch. The room that was
// active when last used wins, unless it is gone, archived or gated
// (missing folder / repo mismatch); then it is the first open room.

import type { RoomKey } from "./daemonKeys.ts";
import type { Room } from "./types.ts";

export function pickBootRoom(
	rooms: Room[],
	remembered: RoomKey | null,
	gated: ReadonlySet<RoomKey>,
): RoomKey | undefined {
	if (remembered !== null) {
		const hit = rooms.find((r) => r.key === remembered && !r.archived && !gated.has(r.key));
		if (hit) return hit.key;
	}
	return rooms.find((r) => !r.archived)?.key;
}

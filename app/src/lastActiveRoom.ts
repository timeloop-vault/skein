// #767: which room Skein opens on after a relaunch. The room that was
// active when last used wins, unless it is gone, archived or gated
// (missing folder / repo mismatch); then it is the first open room.

import type { Room } from "./types.ts";

export function pickBootRoom(
	rooms: Room[],
	remembered: string | null,
	gated: ReadonlySet<string>,
): string | undefined {
	if (remembered !== null && !gated.has(remembered)) {
		const hit = rooms.find((r) => r.id === remembered && !r.archived);
		if (hit) return hit.id;
	}
	return rooms.find((r) => !r.archived)?.id;
}

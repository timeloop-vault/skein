// #164: re-check the active room's folder every time it becomes active —
// covers a folder deleted (or a worktree removed) while Skein was pointed at
// a different tab, which no watcher tells us about. Hydrate and unarchive
// cover the other two ways a room starts being rendered.

import { type MutableRefObject, useEffect } from "react";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { Room } from "./types.ts";

export function useActiveRoomFolderCheck(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomId: ActiveRoomKey,
	checkRoomFolder: (room: Room) => Promise<void>,
): void {
	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef is a ref, stable across renders.
	useEffect(() => {
		const room = roomsRef.current.find((r) => r.key === activeRoomId);
		if (room) void checkRoomFolder(room);
	}, [activeRoomId, checkRoomFolder]);
}

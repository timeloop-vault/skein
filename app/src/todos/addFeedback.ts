// The one place that adds a todo AND tells the user what happened (#335):
// shared by the Mod+T / Mod+Shift+T shortcuts and the tab context menu.
// The confirmation is an "info" toast (toastStack.ts) pushed directly, so it
// never reaches the OS-notification path.

import type { MutableRefObject } from "react";
import type { HarnessKey, RoomKey } from "../daemonKeys.ts";
import type { ActiveRoomKey } from "../roomKeys.ts";
import type { NewToast } from "../toastStack.ts";
import type { Room } from "../types.ts";
import type { TodoScope } from "./model.ts";

export function todoAddMessage(scope: TodoScope, added: boolean, offline = false): string {
	// #989: a room of a host that is not connected takes no writes, so it never
	// reads "Added" (or "Already in").
	if (offline && scope === "room") return "Host not connected — todo not added";
	const list = scope === "global" ? "global" : "room";
	return added ? `Added to ${list} todos` : `Already in ${list} todos`;
}

export type AddTodoWithFeedback = (scope: TodoScope, room: RoomKey, harness?: HarnessKey) => void;

export function makeAddTodoWithFeedback(
	roomsRef: MutableRefObject<Room[]>,
	add: (scope: TodoScope, room: RoomKey, harness?: HarnessKey) => boolean,
	pushToast: (entry: NewToast) => void,
	isOffline: (room: RoomKey) => boolean = () => false,
): AddTodoWithFeedback {
	return (scope, roomKey, harnessKey) => {
		const room = roomsRef.current.find((r) => r.key === roomKey);
		if (!room) return;
		const offline = isOffline(roomKey);
		const added = add(scope, roomKey, harnessKey);
		const harness =
			(harnessKey === undefined
				? room.harnesses.find((h) => h.id === room.activeHarnessId)
				: room.harnesses.find((h) => h.key === harnessKey)) ?? room.harnesses[0];
		pushToast({
			id: `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`,
			room: room.key,
			harness: harness?.key ?? null,
			kind: harness?.kind ?? "byoh",
			roomName: room.name,
			harnessName: harness?.name ?? "",
			state: "info",
			message: todoAddMessage(scope, added, offline),
		});
	};
}

/** The (room, harness) a shortcut targets: the active room and its active
 *  harness, or room-only when it has none. */
export function activeTodoTarget(
	rooms: readonly Room[],
	activeRoomId: ActiveRoomKey,
): { room: RoomKey; harness?: HarnessKey } | null {
	const room = rooms.find((r) => r.key === activeRoomId);
	if (!room) return null;
	const harness = room.harnesses.find((h) => h.id === room.activeHarnessId);
	return harness ? { room: room.key, harness: harness.key } : { room: room.key };
}

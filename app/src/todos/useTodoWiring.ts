// App.tsx wiring for the manual todo list (#335): the todo store, the
// add-with-toast handler the shortcuts and tab menus share, and the Control
// Center overlay that renders the list (#492).

import { useMemo } from "react";
import { useControlCenter } from "../controlCenter/useControlCenter.ts";
import type { HarnessKey, RoomKey } from "../daemonKeys.ts";
import { isOfflineRoom, isOfflineRoomKey } from "../hosts/offlineRoom.ts";
import type { StripSegment } from "../roomGroups.ts";
import type { NewToast } from "../toastStack.ts";
import type { useRoomsStore } from "../useRoomsStore.ts";
import { makeAddTodoWithFeedback } from "./addFeedback.ts";
import { useTodos } from "./useTodos.ts";

export function useTodoWiring(
	store: Pick<
		ReturnType<typeof useRoomsStore>,
		| "rooms"
		| "roomsRef"
		| "activeRooms"
		| "activeRoomId"
		| "setActiveRoomId"
		| "roomSelectSeq"
		| "hostPresenceOf"
	>,
	pushToast: (entry: NewToast) => void,
	segments: StripSegment[],
	selectHarness: (room: RoomKey, harness: HarnessKey) => void,
) {
	const { activeRooms, activeRoomId, setActiveRoomId, hostPresenceOf } = store;
	// #989: the room key alone says which daemon a todo write would go to.
	const isOffline = (key: RoomKey) => isOfflineRoomKey(key, hostPresenceOf);
	const todos = useTodos(store.rooms, isOffline);
	const addTodo = makeAddTodoWithFeedback(store.roomsRef, todos.add, pushToast, isOffline);
	// #989: the Control Center reads nothing from a host that is not connected.
	const offline = useMemo(
		() =>
			new Set<RoomKey>(
				activeRooms.filter((r) => isOfflineRoom(r, hostPresenceOf)).map((r) => r.key),
			),
		[activeRooms, hostPresenceOf],
	);
	const cc = useControlCenter(
		activeRooms,
		segments,
		activeRoomId,
		setActiveRoomId,
		store.roomSelectSeq,
		selectHarness,
		todos,
		offline,
	);
	return { addTodo, cc };
}

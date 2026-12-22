// #734: keeps the client consistent when the daemon changes rooms under it
// (agent verbs close_room / close_harness arrive only as `rooms-changed`).
// Runs on every `rooms` change; both parts are no-ops after this client's own
// close paths, which already moved the selection and forgot the harnesses.
// #1026: it also selects a room when nothing is selected once the local load
// is done, e.g. when the first rooms arrive later from a remote host.

import {
	type Dispatch,
	type MutableRefObject,
	type SetStateAction,
	useEffect,
	useRef,
} from "react";
import { claudeVersionStore } from "./claudeVersionStore.ts";
import { loadLastActiveRoom } from "./prefs.ts";
import type { RenameTarget } from "./RoomStrip.tsx";
import { goneHarnessIds, repairedActiveRoomId } from "./remoteRoomEffects.ts";
import { forgetReported } from "./reportedSessions.ts";
import type { LastUsedByGroup } from "./roomGroups.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { Room } from "./types.ts";

export function useRemoteRoomRepair(
	rooms: Room[],
	loaded: boolean,
	activeRoomId: ActiveRoomKey,
	lastUsedByGroupRef: MutableRefObject<LastUsedByGroup>,
	setActiveRoomId: Dispatch<SetStateAction<ActiveRoomKey>>,
	setRenaming: Dispatch<SetStateAction<RenameTarget | null>>,
) {
	const prevRef = useRef<Room[] | null>(null);

	useEffect(() => {
		if (!loaded) return;
		const prev = prevRef.current;
		prevRef.current = rooms;
		if (prev !== null && prev !== rooms) {
			for (const id of goneHarnessIds(prev, rooms)) {
				claudeVersionStore.forget(id);
				forgetReported(id);
			}
		}
		const next = repairedActiveRoomId(
			rooms,
			activeRoomId,
			lastUsedByGroupRef.current,
			activeRoomId === "" ? loadLastActiveRoom() : null,
		);
		if (next === null) return;
		// A selection made between render and effect wins.
		setActiveRoomId((cur) => (cur === activeRoomId ? next : cur));
		setRenaming((cur) => (cur?.key === activeRoomId ? null : cur));
	}, [rooms, loaded, activeRoomId, lastUsedByGroupRef, setActiveRoomId, setRenaming]);
}

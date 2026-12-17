// App-level half of `openInRoomFiles` (#873; #399 reuses it): registers the
// handler that needs rooms state. Everything is read through refs so the
// one registration (mount) always sees the latest closures.

import { type MutableRefObject, useEffect, useRef } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { pickFilesHarness, requestFilesOpen, setOpenInFilesHandler } from "./filesControl.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { Room } from "./types.ts";

export function useOpenInFiles(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>,
	switchRoom: (room: RoomKey) => void,
	switchHarnessInRoom: (room: RoomKey, harness: HarnessKey) => void,
	ensureFilesHarness: (room: RoomKey) => Promise<HarnessKey | undefined>,
) {
	const latest = useRef({ switchRoom, switchHarnessInRoom, ensureFilesHarness });
	latest.current = { switchRoom, switchHarnessInRoom, ensureFilesHarness };

	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef/activeRoomIdRef are refs passed in from App.tsx (stable); the rest goes through `latest`.
	useEffect(() => {
		setOpenInFilesHandler({
			// The root FilesBody will join `rel` onto (HarnessPaneBody: `h.cwd ??
			// room.cwd`), of the harness `open` will pick; a new one gets room.cwd.
			rootOf: (roomId) => {
				const room = roomsRef.current.find((r) => r.key === roomId);
				if (!room) return undefined;
				return pickFilesHarness(room)?.cwd ?? room.cwd;
			},
			open: async (roomId, rel) => {
				const room = roomsRef.current.find((r) => r.key === roomId);
				// An archived room has no live bodies to show the file in.
				if (!room || room.archived) return false;
				const harness =
					pickFilesHarness(room)?.key ?? (await latest.current.ensureFilesHarness(room.key));
				if (!harness) return false;
				if (activeRoomIdRef.current !== room.key) latest.current.switchRoom(room.key);
				latest.current.switchHarnessInRoom(room.key, harness);
				// Parked until the pane mounts if it is not registered yet.
				requestFilesOpen(harness, rel);
				return true;
			},
		});
		return () => setOpenInFilesHandler(null);
	}, []);
}

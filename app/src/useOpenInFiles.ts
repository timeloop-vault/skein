// App-level half of `openInRoomFiles` (#873; #399 reuses it): registers the
// handler that needs rooms state. Everything is read through refs so the
// one registration (mount) always sees the latest closures.

import { type MutableRefObject, useEffect, useRef } from "react";
import { pickFilesHarness, requestFilesOpen, setOpenInFilesHandler } from "./filesControl.ts";
import type { Room } from "./types.ts";

export function useOpenInFiles(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomIdRef: MutableRefObject<string>,
	switchRoom: (roomId: string) => void,
	switchHarnessInRoom: (roomId: string, harnessId: string) => void,
	ensureFilesHarness: (roomId: string) => Promise<string | undefined>,
) {
	const latest = useRef({ switchRoom, switchHarnessInRoom, ensureFilesHarness });
	latest.current = { switchRoom, switchHarnessInRoom, ensureFilesHarness };

	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef/activeRoomIdRef are refs passed in from App.tsx (stable); the rest goes through `latest`.
	useEffect(() => {
		setOpenInFilesHandler({
			// The root FilesBody will join `rel` onto (HarnessPaneBody: `h.cwd ??
			// room.cwd`), of the harness `open` will pick; a new one gets room.cwd.
			rootOf: (roomId) => {
				const room = roomsRef.current.find((r) => r.id === roomId);
				if (!room) return undefined;
				return pickFilesHarness(room)?.cwd ?? room.cwd;
			},
			open: async (roomId, rel) => {
				const room = roomsRef.current.find((r) => r.id === roomId);
				// An archived room has no live bodies to show the file in.
				if (!room || room.archived) return false;
				const harnessId =
					pickFilesHarness(room)?.id ?? (await latest.current.ensureFilesHarness(roomId));
				if (!harnessId) return false;
				if (activeRoomIdRef.current !== roomId) latest.current.switchRoom(roomId);
				latest.current.switchHarnessInRoom(roomId, harnessId);
				// Parked until the pane mounts if it is not registered yet.
				requestFilesOpen(harnessId, rel);
				return true;
			},
		});
		return () => setOpenInFilesHandler(null);
	}, []);
}

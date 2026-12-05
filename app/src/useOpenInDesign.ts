// App-level half of `openInRoomDesign` (#875): registers the handler that
// needs rooms state. Read through refs so the one registration (mount)
// always sees the latest closures. Mirrors useOpenInFiles.

import { type MutableRefObject, useEffect, useRef } from "react";
import { pickDesignHarness } from "./designFocus.ts";
import { setOpenInDesignHandler } from "./designOpen.ts";
import type { Room } from "./types.ts";

/** The slices of useAppSettings / useHarnessActions this needs. */
interface DesignOpenSettings {
	dockedDesign: Record<string, boolean | undefined>;
	showDockedDesign: (roomId: string, harnessId: string) => void;
}
interface DesignOpenActions {
	setHarnessDesignEntry: (roomId: string, harnessId: string, entry: string) => void;
	switchHarnessInRoom: (roomId: string, harnessId: string) => void;
}

/** The root a design entry resolves against: the first design harness's
 *  `cwd ?? room.cwd` (DesignHarnessBody), room.cwd for a new one. */
function designRoot(room: Room): string | undefined {
	return room.harnesses.find((h) => h.kind === "design")?.cwd ?? room.cwd;
}

export function useOpenInDesign(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomIdRef: MutableRefObject<string>,
	switchRoom: (roomId: string) => void,
	creation: { ensureDesignHarness: (roomId: string) => Promise<string | undefined> },
	settings: DesignOpenSettings,
	actions: DesignOpenActions,
) {
	const latest = useRef({ switchRoom, creation, settings, actions });
	latest.current = { switchRoom, creation, settings, actions };

	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef/activeRoomIdRef are refs passed in from App.tsx (stable); the rest goes through `latest`.
	useEffect(() => {
		setOpenInDesignHandler({
			// DesignHarnessBody resolves the entry against `h.cwd ?? room.cwd`.
			rootOf: (roomId) => {
				const room = roomsRef.current.find((r) => r.id === roomId);
				return room ? designRoot(room) : undefined;
			},
			open: async (roomId, rel) => {
				const room = roomsRef.current.find((r) => r.id === roomId);
				// An archived room has no live bodies to show the file in.
				if (!room || room.archived) return false;
				// Only harnesses on the root `rootOf` resolved `rel` against.
				const root = designRoot(room);
				const sameRoot = {
					harnesses: room.harnesses.filter(
						(h) => h.kind === "design" && (h.cwd ?? room.cwd) === root,
					),
				};
				const pick = pickDesignHarness(sameRoot, rel);
				const harnessId =
					pick?.harnessId ?? (await latest.current.creation.ensureDesignHarness(roomId));
				if (!harnessId) return false;
				const { settings: s, actions: a } = latest.current;
				if (!pick || pick.setEntry) a.setHarnessDesignEntry(roomId, harnessId, rel);
				if (activeRoomIdRef.current !== roomId) latest.current.switchRoom(roomId);
				// Dock-aware, like showInDesign in RoomWorkspace (#551).
				if (s.dockedDesign[harnessId]) s.showDockedDesign(roomId, harnessId);
				else a.switchHarnessInRoom(roomId, harnessId);
				return true;
			},
		});
		return () => setOpenInDesignHandler(null);
	}, []);
}

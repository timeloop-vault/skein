// App-level half of `openInRoomDesign` (#875): registers the handler that
// needs rooms state. Read through refs so the one registration (mount)
// always sees the latest closures. Mirrors useOpenInFiles.

import { type MutableRefObject, useEffect, useRef } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { pickDesignHarness } from "./designFocus.ts";
import { setOpenInDesignHandler } from "./designOpen.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { Room } from "./types.ts";

/** The slices of useAppSettings / useHarnessActions this needs. */
interface DesignOpenSettings {
	dockedDesign: Record<HarnessKey, boolean | undefined>;
	showDockedDesign: (room: RoomKey, harness: HarnessKey) => void;
}
interface DesignOpenActions {
	setHarnessDesignEntry: (room: RoomKey, harness: HarnessKey, entry: string) => void;
	switchHarnessInRoom: (room: RoomKey, harness: HarnessKey) => void;
}

/** The root a design entry resolves against: the first design harness's
 *  `cwd ?? room.cwd` (DesignHarnessBody), room.cwd for a new one. */
function designRoot(room: Room): string | undefined {
	return room.harnesses.find((h) => h.kind === "design")?.cwd ?? room.cwd;
}

export function useOpenInDesign(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>,
	switchRoom: (room: RoomKey) => void,
	creation: { ensureDesignHarness: (room: RoomKey) => Promise<HarnessKey | undefined> },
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
				const room = roomsRef.current.find((r) => r.key === roomId);
				return room ? designRoot(room) : undefined;
			},
			open: async (roomId, rel) => {
				const room = roomsRef.current.find((r) => r.key === roomId);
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
				const harness = pick
					? pick.harnessId
					: await latest.current.creation.ensureDesignHarness(room.key);
				if (!harness) return false;
				const { settings: s, actions: a } = latest.current;
				if (!pick || pick.setEntry) a.setHarnessDesignEntry(room.key, harness, rel);
				if (activeRoomIdRef.current !== room.key) latest.current.switchRoom(room.key);
				// Dock-aware, like showInDesign in RoomWorkspace (#551).
				if (s.dockedDesign[harness]) s.showDockedDesign(room.key, harness);
				else a.switchHarnessInRoom(room.key, harness);
				return true;
			},
		});
		return () => setOpenInDesignHandler(null);
	}, []);
}

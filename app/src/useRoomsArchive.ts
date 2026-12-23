// Archive / unarchive / delete / retire half of useRoomsStore (#459
// split of #19). State and refs are owned by useRoomsStore and passed
// in, so hook order there is unchanged.

import {
	type Dispatch,
	type MutableRefObject,
	type SetStateAction,
	useCallback,
	useRef,
} from "react";
import { reportRoomCommandFailure } from "./argvFailure.ts";
import { claudeVersionStore } from "./claudeVersionStore.ts";
import { confirmDialog } from "./confirmDialog.ts";
import type { RoomKey } from "./daemonKeys.ts";
import { filesRegistry } from "./filesRegistry.ts";
import { type HostPresenceOf, isOfflineRoomKey } from "./hosts/offlineRoom.ts";
import type { RenameTarget } from "./RoomStrip.tsx";
import { forgetReported } from "./reportedSessions.ts";
import { groupByDaemon } from "./roomCommands.ts";
import { type LastUsedByGroup, nextActiveAfterClose } from "./roomGroups.ts";
import { type ActiveRoomKey, toWireRoom } from "./roomKeys.ts";
import {
	requestArchiveRoom,
	requestCreateRooms,
	requestDeleteRooms,
	requestSetRoomsRetired,
	requestUnarchiveRoom,
} from "./roomLifecycleCommands.ts";
import type { Room } from "./types.ts";

export interface RoomsArchiveDeps {
	activeRoomIdRef: MutableRefObject<ActiveRoomKey>;
	activeRooms: Room[];
	roomsRef: MutableRefObject<Room[]>;
	lastUsedByGroupRef: MutableRefObject<LastUsedByGroup>;
	setActiveRoomId: Dispatch<SetStateAction<ActiveRoomKey>>;
	/** The user's own pick of a room (reopen, focus). */
	switchRoom: (key: RoomKey) => void;
	setRenaming: Dispatch<SetStateAction<RenameTarget | null>>;
	hostPresenceOf: HostPresenceOf;
}

export function useRoomsArchive(d: RoomsArchiveDeps) {
	const {
		activeRoomIdRef,
		activeRooms,
		roomsRef,
		lastUsedByGroupRef,
		setActiveRoomId,
		switchRoom,
		setRenaming,
		hostPresenceOf,
	} = d;

	const closeRoom = async (key: RoomKey) => {
		// #989: a room of a host that is not connected has no daemon to archive
		// it; quiet no-op, before any confirm.
		if (isOfflineRoomKey(key, hostPresenceOf)) return;
		// Confirm before close — rooms can hold a lot of state and the
		// prototype has no undo (well, now there's the reopen modal —
		// but the user shouldn't have to discover that). #242: an
		// in-app dialog (confirmDialog.ts / ConfirmDialog.tsx), not
		// `plugin-dialog`'s native confirm() — it doesn't pick up
		// Skein's theme, and window.confirm is silently no-op'd in
		// WebKit without a host-side handler.
		// #185: name unsaved editor buffers — archived rooms come back,
		// unsaved buffer text doesn't.
		const target = roomsRef.current.find((r) => r.key === key);
		const dirty = filesRegistry.anyDirty(target?.harnesses.map((h) => h.key) ?? []);
		const msg =
			dirty.length > 0
				? `Close this room? Any running harnesses will be killed and ${dirty.length} unsaved file${dirty.length === 1 ? "" : "s"} (${dirty.join(", ")}) discarded.`
				: "Close this room? Any running harnesses will be killed.";
		let ok: boolean;
		try {
			ok = await confirmDialog({
				title: "Close room",
				message: msg,
				confirmLabel: "Close room",
				cancelLabel: "Cancel",
				kind: "warning",
			});
		} catch (err) {
			console.error("[skein] confirmDialog failed:", err);
			return;
		}
		if (!ok) return;
		// Chapter 6 phase 2: archive instead of delete. Tab strip filters
		// archived out; reopen modal lists them.
		try {
			await requestArchiveRoom(key);
		} catch (err) {
			console.warn("[skein] archive room refused:", err);
			return;
		}
		for (const h of target?.harnesses ?? []) {
			claudeVersionStore.forget(h.key);
			forgetReported(h.key);
		}
		if (key === activeRoomIdRef.current) {
			const nextActive = nextActiveAfterClose(activeRooms, key, lastUsedByGroupRef.current);
			setActiveRoomId(nextActive?.key ?? "");
		}
		// #241: archiving is the only path that can remove a room out from
		// under an in-progress rename (the tab strip only ever renders
		// active rooms, and rename is only ever started on one) — clear
		// explicitly rather than relying on the input's own blur-on-unmount
		// commit, which would otherwise write the room's name right back
		// onto an archived room no tab shows any more.
		setRenaming((cur) => (cur?.key === key ? null : cur));
	};

	// The single un-archive path (reopen modal, OS-notification click, group
	// placeholder). #758 batch 2: the daemon's `UnarchiveRoom` does the
	// state change; the room reaches `rooms` on rooms-changed.
	//
	// There is no client resume rewrite here any more (#153/#170/#508). Since
	// #752 the daemon derives the argv from the record at spawn and probes the
	// session then (a Claude id with no transcript spawns `--session-id <id>`,
	// not `--resume`), so the stored `cmd` is not read for claude/opencode/
	// hermes. `sessionId` is daemon-owned (#755), so a client-side drop never
	// reached the daemon anyway, and `UnarchiveRoom` itself returns a harness
	// left in a post-exit shell to its tool.
	const unarchiveRoom = useCallback(
		async (key: RoomKey) => {
			const room = roomsRef.current.find((r) => r.key === key);
			// Already active: it's mounted and running. Just focus it.
			if (!room?.archived) {
				switchRoom(key);
				return;
			}
			// #842: the daemon judges the folder as part of the unarchive; a
			// missing folder or another repo shows as `room.gate` once it lands.
			try {
				await requestUnarchiveRoom(key);
			} catch (err) {
				// A second unarchive (double-click, notification click) that
				// already landed: the room is open, just focus it.
				if (!(err instanceof Error && err.message.includes("not_archived"))) {
					reportRoomCommandFailure("reopen the room", err, room);
					return;
				}
			}
			switchRoom(key);
		},
		[roomsRef, switchRoom],
	);
	// The OS-notification listener is []-keyed (re-registering it on
	// every render would leak native listeners), so it reaches the
	// current unarchiveRoom through a ref rather than closing over it.
	const unarchiveRoomRef = useRef(unarchiveRoom);
	unarchiveRoomRef.current = unarchiveRoom;

	// #758 batch 2: every write below is a daemon command; `rooms` follows
	// the rooms-changed event, with no local write and no optimistic echo.
	const warn = (what: string) => (err: unknown) => console.warn(`[skein] ${what} refused:`, err);

	// #89: permanently drop an archived room.
	const deleteRoomForever = (key: RoomKey) => {
		void requestDeleteRooms([key]).catch(warn("delete room"));
	};

	// #89: undo a just-deleted room - re-create it with its `archived`
	// flag intact, so it returns to the reopen list (not the tab strip).
	const restoreRoom = (room: Room) => restoreRooms([room]);

	// #417: batch forms for Reopen's multi-select.
	const deleteRoomsForever = (keys: readonly RoomKey[]) => {
		void requestDeleteRooms([...keys]).catch(warn("delete rooms"));
	};

	function restoreRooms(restored: Room[]) {
		// No "already present" filter: Undo can land before the delete's rooms-changed
		// event, and commands are serialised so the delete reaches the daemon first.
		// An `exists` refusal rejects the whole helper though the other creates ran: warn only.
		if (restored.length === 0) return;
		// One create call per daemon: a room goes back to the daemon it came from.
		for (const [daemon, group] of groupByDaemon(restored, (r) => r.daemon)) {
			void requestCreateRooms(daemon, group.map(toWireRoom)).catch(warn("restore rooms"));
		}
	}

	const retireRooms = (keys: readonly RoomKey[]) => {
		void requestSetRoomsRetired([...keys], true).catch(warn("retire rooms"));
	};

	const unretireRooms = (keys: readonly RoomKey[]) => {
		void requestSetRoomsRetired([...keys], false).catch(warn("unretire rooms"));
	};

	return {
		closeRoom,
		unarchiveRoom,
		unarchiveRoomRef,
		deleteRoomForever,
		restoreRoom,
		deleteRoomsForever,
		restoreRooms,
		retireRooms,
		unretireRooms,
	};
}

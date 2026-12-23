// Room lifecycle + persistence state, extracted out of App.tsx (#19) —
// pure move, no behaviour change. Owns the `rooms` array itself (hydrate
// from sqlite on boot, daemon-driven changes after that, #167 quarantine/backup
// surfacing), the active-room/harness selection, per-room folder-missing
// tracking (#164), and the close/unarchive/delete/restore room lifecycle.
// App.tsx destructures the return value at the spot this state used to be
// declared.
//
// #459: the state and refs stay here; the behaviour is split by the
// question a reader has — useRoomsHydrate (boot load, repo
// metadata sync), useRoomsArchive (close / unarchive / delete / retire)
// and useRoomsRepoIdentity (missing-folder recovery, #418 identity
// actions) — over roomsStoreProbe (the non-React probes).

import {
	type Dispatch,
	type MutableRefObject,
	type SetStateAction,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
} from "react";
import type { DaemonId, RoomKey } from "./daemonKeys.ts";
import type { HostPresence } from "./hosts/hostPresence.ts";
import { saveLastActiveRoom } from "./prefs.ts";
import type { RenameTarget } from "./RoomStrip.tsx";
import { gatedRooms, recheckGate } from "./roomGate.ts";
import type { LastUsedByGroup } from "./roomGroups.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { Room } from "./types.ts";
import { useHostRooms } from "./useHostRooms.ts";
import { useRemoteRoomRepair } from "./useRemoteRoomRepair.ts";
import { useRoomsArchive } from "./useRoomsArchive.ts";
import { useRoomsHydrate } from "./useRoomsHydrate.ts";
import { useRoomsRepoIdentity } from "./useRoomsRepoIdentity.ts";

export function useRoomsStore(
	setRenaming: Dispatch<SetStateAction<RenameTarget | null>>,
	lastUsedByGroupRef: MutableRefObject<LastUsedByGroup>,
) {
	const [rooms, setRooms] = useState<Room[]>([]);
	const roomsRef = useRef(rooms);
	roomsRef.current = rooms;
	const [activeRoomId, setActiveRoomId] = useState<ActiveRoomKey>("");
	const activeRoomIdRef = useRef(activeRoomId);
	activeRoomIdRef.current = activeRoomId;

	// Chapter 6 phase 2: split rooms into active (rendered as tabs) and
	// archived (hidden, listed in the reopen modal). Tab strip, command
	// palette, the room useMemo below, and Mod+1..9 all key off active.
	const activeRooms = useMemo(() => rooms.filter((r) => !r.archived), [rooms]);
	const archivedRooms = useMemo(
		() =>
			rooms
				.filter((r) => r.archived)
				.slice()
				.sort((a, b) => (b.archived ?? 0) - (a.archived ?? 0)),
		[rooms],
	);
	// #76: mirrors `unarchiveRoomRef` — a placeholder-lead click
	// needs the current archived list without becoming a dep of the
	// callback that's stashed in a ref itself.
	const archivedRoomsRef = useRef(archivedRooms);
	archivedRoomsRef.current = archivedRooms;

	// Phase 3: hydrate rooms from sqlite on boot. Until that round-trips,
	// `loaded` stays false and the rooms state is not installed —
	// the empty initial state must never stand in for rooms not yet read.
	const [loaded, setLoaded] = useState(false);
	// #767: remember the active room for the next launch. Parked until
	// loaded so the boot "" never overwrites the pref.
	useEffect(() => {
		if (loaded && activeRoomId) saveLastActiveRoom(activeRoomId);
	}, [loaded, activeRoomId]);
	// #167: the boot load failed wholesale (sqlite open/read error).
	// While set, `loaded` stays false and no rooms state is installed —
	// the empty in-memory state must never stand in for the unread DB —
	// and the boot shell shows a retry surface instead of a blank pane.
	const [loadFailed, setLoadFailed] = useState<string | null>(null);
	// #167: rows the backend quarantined during an otherwise-good load.
	const [quarantinedCount, setQuarantinedCount] = useState(0);
	// #167: the live table was empty but skein.db.bak holds N rooms —
	// a vanished/recreated db must not masquerade as a fresh install.
	const [backupRoomCount, setBackupRoomCount] = useState<number | null>(null);
	// #842: the missing-folder (#164) and repo-mismatch (#418) gates are the
	// daemon's verdict on the room record (`Room.gate`); these sets are
	// derived from the projected rooms, never written locally. A gated room
	// renders its card instead of HarnessColumn, and the daemon refuses to
	// spawn into it whatever the webview shows.
	const { missing: missingFolders, mismatched: mismatchedRooms } = useMemo(
		() => gatedRooms(rooms),
		[rooms],
	);
	// #167: once any hydrate has succeeded, a late rejection from a
	// concurrent sibling call (dev StrictMode double-mount) must not
	// set loadFailed — that would show the failure for the whole
	// session with no visible surface (the retry card only renders
	// pre-load).
	const hydratedOnceRef = useRef(false);
	// #294: mirrors `loaded`, set at the exact same call site — unlike
	// `hydratedOnceRef` (flipped as soon as the load returns), this is
	// only true once `rooms` actually holds the hydrated set. A live
	// click-listener poke (the open-request drain) that lands in that
	// gap must not run against the still-empty `roomsRef`.
	const loadedRef = useRef(false);
	// #164: ask the daemon to re-judge a room's folder whenever the room
	// becomes active. The verdict arrives on the room record; the answer is
	// not used here and a failure is only logged.
	// #989: a stub room of an offline host has no daemon to ask. Read through a
	// ref so the callback stays stable (App re-runs it on identity change).
	const hostPresenceOfRef = useRef<(daemon: DaemonId) => HostPresence | null>(() => null);
	const checkRoomFolder = useCallback(async (room: Room) => {
		const presence = hostPresenceOfRef.current(room.daemon);
		if (presence !== null && presence.kind !== "live") return;
		try {
			await recheckGate(room.key);
		} catch (err) {
			console.warn(`[skein] gate recheck failed for room ${room.id}:`, err);
		}
	}, []);
	const { hydrateRooms, flushRoomsSave, projection } = useRoomsHydrate({
		setRooms,
		setActiveRoomId,
		setLoaded,
		setLoadFailed,
		setQuarantinedCount,
		setBackupRoomCount,
		hydratedOnceRef,
		loadedRef,
	});
	// #989: the paired hosts' rooms, live or cached stubs. Independent of
	// `loaded` and of the local failure state above. A stub room is inert:
	// its harnesses are empty, so nothing mounts or spawns for it.
	const { hosts, hostPresenceOf } = useHostRooms({ projection, setRooms, rooms });
	hostPresenceOfRef.current = hostPresenceOf;

	const room = useMemo(() => rooms.find((r) => r.key === activeRoomId), [rooms, activeRoomId]);
	const activeHarness = room?.harnesses.find((h) => h.id === room.activeHarnessId);

	// #560: bumps on every user room selection, even of the already-active
	// room, so the Control Center can close on a re-select (an id-change effect
	// can't see that).
	const [roomSelectSeq, setRoomSelectSeq] = useState(0);
	// Every user selection goes through here: the bump also dismisses a pending
	// room's placeholder (#449).
	const switchRoom = useCallback((key: RoomKey) => {
		setActiveRoomId(key);
		setRoomSelectSeq((n) => n + 1);
		// Pending-notification clearing for the now-displayed harness
		// is handled by a useEffect elsewhere — it covers every path
		// that changes the (active room, active harness) tuple, not
		// just tab clicks (Mod+1..9, Mod+Tab, palette, initial load).
	}, []);

	const {
		closeRoom,
		unarchiveRoom,
		unarchiveRoomRef,
		deleteRoomForever,
		restoreRoom,
		deleteRoomsForever,
		restoreRooms,
		retireRooms,
		unretireRooms,
	} = useRoomsArchive({
		activeRoomIdRef,
		activeRooms,
		roomsRef,
		lastUsedByGroupRef,
		setActiveRoomId,
		switchRoom,
		setRenaming,
		hostPresenceOf,
	});

	useRemoteRoomRepair(
		rooms,
		loaded,
		activeRoomId,
		lastUsedByGroupRef,
		setActiveRoomId,
		setRenaming,
	);

	const { recreateMissingWorktree, pickMissingFolder, confirmSameRepo, retireMismatchedRoom } =
		useRoomsRepoIdentity({
			activeRooms,
			roomsRef,
			activeRoomIdRef,
			lastUsedByGroupRef,
			setActiveRoomId,
			setRenaming,
			hostPresenceOf,
		});

	return {
		retireRooms,
		unretireRooms,
		deleteRoomsForever,
		restoreRooms,
		rooms,
		setRooms,
		roomsRef,
		activeRoomId,
		setActiveRoomId,
		activeRoomIdRef,
		loaded,
		loadedRef,
		loadFailed,
		setLoadFailed,
		quarantinedCount,
		setQuarantinedCount,
		backupRoomCount,
		setBackupRoomCount,
		missingFolders,
		mismatchedRooms,
		confirmSameRepo,
		retireMismatchedRoom,
		checkRoomFolder,
		hosts,
		hostPresenceOf,
		hydrateRooms,
		flushRoomsSave,
		activeRooms,
		archivedRooms,
		archivedRoomsRef,
		room,
		activeHarness,
		unarchiveRoom,
		unarchiveRoomRef,
		recreateMissingWorktree,
		pickMissingFolder,
		deleteRoomForever,
		restoreRoom,
		closeRoom,
		switchRoom,
		roomSelectSeq,
	};
}

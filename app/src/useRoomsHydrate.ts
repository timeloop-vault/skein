// Hydrate half of useRoomsStore (#459 split of #19): the
// boot load from sqlite and the #167 hardening (rooms state not installed
// until a successful load, quarantine/backup surfacing). State and refs are
// owned by useRoomsStore and passed in, so hook order there is unchanged.

import { invoke } from "@tauri-apps/api/core";
import {
	type Dispatch,
	type MutableRefObject,
	type SetStateAction,
	useCallback,
	useEffect,
} from "react";
import type { DaemonId } from "./daemonKeys.ts";
import { hydrateFailure } from "./hydrateFailure.ts";
import { pickBootRoom } from "./lastActiveRoom.ts";
import { loadLastActiveRoom } from "./prefs.ts";
import { resolveLocalDaemonId } from "./resolveLocalDaemonId.ts";
import { gatedRooms } from "./roomGate.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { DbLoadOutcome } from "./roomsStoreProbe.ts";
import type { Room } from "./types.ts";
import { useRoomsProjection } from "./useRoomsProjection.ts";

export interface RoomsHydrateDeps {
	setRooms: Dispatch<SetStateAction<Room[]>>;
	setActiveRoomId: Dispatch<SetStateAction<ActiveRoomKey>>;
	setLoaded: Dispatch<SetStateAction<boolean>>;
	setLoadFailed: Dispatch<SetStateAction<string | null>>;
	setQuarantinedCount: Dispatch<SetStateAction<number>>;
	setBackupRoomCount: Dispatch<SetStateAction<number | null>>;
	hydratedOnceRef: MutableRefObject<boolean>;
	loadedRef: MutableRefObject<boolean>;
}

export function useRoomsHydrate(d: RoomsHydrateDeps) {
	const {
		setRooms,
		setActiveRoomId,
		setLoaded,
		setLoadFailed,
		setQuarantinedCount,
		setBackupRoomCount,
		hydratedOnceRef,
		loadedRef,
	} = d;
	// #758 batch 5: rooms state = the load + the daemon's change events.
	const { beginHydrate, finishHydrate, flushRoomsSave, projection } = useRoomsProjection({
		setRooms,
	});
	const hydrateRooms = useCallback(() => {
		// The local id first, then begin, then the load: events are queued only
		// from `begin` on, and the snapshot is taken after it, so it covers
		// anything that arrived earlier (which the projection dropped).
		// Failure UX as before #986: with no id the load is still called, so a
		// daemon that is down fails with the same message and retry card.
		const loadWithId = async (): Promise<{ outcome: DbLoadOutcome; localId: DaemonId }> => {
			let localId: DaemonId | null = null;
			try {
				localId = await resolveLocalDaemonId();
			} catch (err) {
				console.warn("[skein] local daemon id not resolved before the load:", err);
			}
			if (localId !== null) beginHydrate(localId);
			// No `daemon` argument: none means the local daemon (#985).
			const outcome = await invoke<DbLoadOutcome>("db_load_rooms");
			if (localId === null) {
				// The load worked without an id; ask once more, never install
				// rooms without one (resolve throws a clear message).
				localId = await resolveLocalDaemonId();
				beginHydrate(localId);
				return { outcome: await invoke<DbLoadOutcome>("db_load_rooms"), localId };
			}
			return { outcome, localId };
		};
		loadWithId()
			.then(({ outcome: { rooms: rows, skipped, backupRooms, seq }, localId }) => {
				hydratedOnceRef.current = true;
				// Clear any failure from a concurrent sibling call —
				// success wins, and a stale loadFailed would keep
				// the retry card up (#167 review).
				setLoadFailed(null);
				if (skipped.length > 0) {
					console.warn(
						`[skein] ${skipped.length} room row(s) failed to parse and were quarantined:`,
						skipped,
					);
					setQuarantinedCount(skipped.length);
				}
				if (rows.length === 0 && backupRooms !== undefined && backupRooms > 0) {
					console.warn(`[skein] rooms table is empty but skein.db.bak holds ${backupRooms}`);
					setBackupRoomCount(backupRooms);
				}
				// #731, #753: the daemon already prepared the rows in this load
				// (launch filled, shell claims settled, legacy opencode ports
				// stripped), so they are mounted as they are. #842: they also
				// carry the daemon's gate verdicts (`Room.gate`), so a missing
				// folder or another repo never mounts a harness and the webview
				// probes nothing. Rooms may also have been created while we
				// loaded; finishHydrate folds those in.
				const update = finishHydrate(localId, rows, seq);
				const installed = update([]);
				if (installed.length > 0) {
					setRooms(update);
					// #767: the room last used, else the first *active* one;
					// archived and gated rooms aren't the boot-time selection.
					const { missing, mismatched } = gatedRooms(installed);
					const boot = pickBootRoom(
						installed,
						loadLastActiveRoom(),
						new Set([...missing, ...mismatched]),
					);
					if (boot) setActiveRoomId(boot);
				}
				loadedRef.current = true;
				setLoaded(true);
				// A sibling's failure card may have landed while we were
				// resuming; success wins, or the retry card would stay up.
				setLoadFailed(null);
			})
			.catch((err: unknown) => {
				console.error("[skein] hydrate failed:", err);
				const failure = hydrateFailure(err, loadedRef.current, hydratedOnceRef.current);
				hydratedOnceRef.current = failure.hydratedOnce;
				if (failure.message === null) return;
				// #167: deliberately NOT setLoaded(true) here. Flipping
				// `loaded` with the initial [] still in state would present an
				// empty room list as if it had been read.
				setLoadFailed(failure.message);
			});
	}, [
		beginHydrate,
		finishHydrate,
		hydratedOnceRef,
		loadedRef,
		setActiveRoomId,
		setBackupRoomCount,
		setLoaded,
		setLoadFailed,
		setQuarantinedCount,
		setRooms,
	]);

	useEffect(() => {
		hydrateRooms();
	}, [hydrateRooms]);

	// Rooms are not sent to the daemon from here any more: every write is a
	// room command (#758) and the state follows rooms-changed, see
	// roomsProjection.ts.
	return { hydrateRooms, flushRoomsSave, projection };
}

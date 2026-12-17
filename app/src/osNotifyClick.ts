// #294: pure helpers behind an OS-notification click jump. Split out
// of App.tsx's click-listener glue (window focus, unarchiving,
// setRooms) so the actual decisions — "does this room/harness still
// exist", "should this event trigger a fresh drain" — are testable
// without a DOM or a Tauri window.
//
// #986: a notification target names (daemon, room, harness): two daemons can
// hold the same ids. The shell and the plugin carry it as bare strings
// (`ClickTarget`); it is turned into keys here, on the way back in.

import type { MutableRefObject } from "react";
import {
	asDaemonId,
	type DaemonId,
	type HarnessKey,
	harnessKey,
	type RoomKey,
	roomKey,
} from "./daemonKeys.ts";
import type { Room } from "./types.ts";

/** What an OS notification carries: bare ids and their daemon. */
export type OsNotifyTarget = { daemon: DaemonId; roomId: string; harnessId: string };

/** What comes back from a click. `daemon` is absent or null for a toast shown by
 *  a build from before #986, which belongs to the local daemon. */
export type ClickTarget = { daemon?: string | null; roomId: string; harnessId: string };

export type TargetKeys = { room: RoomKey; harness: HarnessKey };

/** The keys a click names, with a missing daemon read as `local`; null when
 *  there is no daemon to read it as, or the daemon id is malformed. */
export function clickTargetKeys(target: ClickTarget, local: DaemonId | null): TargetKeys | null {
	let daemon: DaemonId | null = local;
	if (typeof target.daemon === "string" && target.daemon !== "") {
		try {
			daemon = asDaemonId(target.daemon);
		} catch {
			return null;
		}
	}
	if (daemon === null || target.roomId === "" || target.harnessId === "") return null;
	return { room: roomKey(daemon, target.roomId), harness: harnessKey(daemon, target.harnessId) };
}

export type JumpDecision = { found: false } | { found: true; hasHarness: boolean };

/** Where an OS-notification click should land, given the rooms known
 * right now. `found: false` covers the room having been closed and
 * deleted since the banner fired (#118) — the caller does nothing.
 * `hasHarness: false` means the harness itself is gone but the room
 * survives, so the caller still switches to the room without touching
 * `activeHarnessId`. Both are looked up on the target's own daemon (#986). */
export function resolveKeyedTarget(
	rooms: readonly Room[],
	target: { room: RoomKey; harness: HarnessKey | null },
): JumpDecision {
	const room = rooms.find((r) => r.key === target.room);
	if (!room) return { found: false };
	return {
		found: true,
		hasHarness: target.harness !== null && room.harnesses.some((h) => h.key === target.harness),
	};
}

export type KeyedJumpDeps = {
	roomsRef: MutableRefObject<Room[]>;
	unarchiveRoomRef: MutableRefObject<(room: RoomKey) => Promise<void>>;
	switchRoomRef: MutableRefObject<(room: RoomKey) => void>;
	selectHarnessRef: MutableRefObject<(room: RoomKey, harness: HarnessKey) => void>;
};

/** The jump to a room (and optionally a harness) for OS-notification clicks:
 *  un-archives the room if needed, then switchRoom so the room-select seq bumps
 *  (closes the Control Center even on a same-room select), then selectHarness —
 *  after the unarchive, whose setRooms would otherwise overwrite the harness
 *  with its pre-await snapshot. Returns the decision; `found: false` does nothing. */
export function jumpToKeys(
	deps: KeyedJumpDeps,
	target: { room: RoomKey; harness: HarnessKey | null },
): JumpDecision {
	const decision = resolveKeyedTarget(deps.roomsRef.current, target);
	if (!decision.found) return decision;
	const { room, harness } = target;
	void deps.unarchiveRoomRef.current(room).then(() => {
		deps.switchRoomRef.current(room);
		if (decision.hasHarness && harness !== null) deps.selectHarnessRef.current(room, harness);
	});
	return decision;
}

/** Windows only (#155/#294): a live `os-notification-clicked` poke
 * should trigger `os_notify_take_pending` only once `rooms` actually
 * holds the hydrated set (the caller's `loadedRef`, mirroring `loaded`
 * — NOT a "hydrate started" flag, since there's an await gap between
 * the two where `roomsRef` is still empty). Before that, the poke is
 * ignored — the post-hydrate drain (run once `loaded` flips true)
 * already owns picking up the pending target, and draining twice for
 * the same click would just be a harmless no-op second call, but
 * draining *before* rooms are loaded would resolve against an empty
 * list and lose the click. */
export function shouldDrainOnClickEvent(loaded: boolean): boolean {
	return loaded;
}

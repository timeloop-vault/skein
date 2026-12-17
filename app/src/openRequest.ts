// Epic #255: opening a folder in Skein from outside it — `skein .`, a
// `skein://open?path=…` link, a second launch with a path. Rust
// (`open_request.rs`) owns arrival and resolution: it canonicalizes the
// path and matches it against the stored rooms with the same matcher
// the agent API's `find_rooms_for_path` uses. What is left for the
// frontend is the one thing only it knows — which room you are in now —
// so this module is that decision, pure and table-tested; the glue is
// `useOpenRequests.ts`.

import {
	asDaemonId,
	type DaemonId,
	type HarnessKey,
	harnessKey,
	type RoomKey,
	roomKey,
} from "./daemonKeys.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { NewToast } from "./toastStack.ts";
import type { Room } from "./types.ts";

export const LINK_ROOM_GONE = "Skein link: that room no longer exists";
export const LINK_HARNESS_GONE = "Skein link: that harness no longer exists";

/** The info toast for a link that named something gone. */
export function linkNoticeToast(
	notice: "roomGone" | "harnessGone",
	room: Pick<Room, "key" | "name"> | undefined,
	now: number,
	rand: number,
): NewToast {
	return {
		id: `t_${now}_${rand.toString(36).slice(2, 8)}`,
		room: room?.key ?? null,
		harness: null,
		kind: "byoh",
		roomName: room?.name ?? "",
		harnessName: "",
		state: "info",
		message: notice === "roomGone" ? LINK_ROOM_GONE : LINK_HARNESS_GONE,
	};
}

/** Mirror of `open_request::OpenTarget`. */
export type OpenTarget =
	| {
			kind: "room";
			/** Equally good owners, best first: all open, or all archived
			 *  (most recently archived first). */
			roomIds: string[];
			archived: boolean;
			/** The requested folder, canonical — New room's seed if none
			 *  of `roomIds` still exists here. */
			folder: string;
	  }
	| { kind: "newRoom"; folder: string }
	| { kind: "missing"; path: string }
	/** A `skein://` room link: jump like an OS-notification click. */
	| {
			kind: "jump";
			roomId: string;
			harnessId: string | null;
			/** The link's daemon id, else the local daemon's; null only before the
			 *  local daemon's first hello (#986). Not validated by Rust. */
			daemon: string | null;
	  };

export type OpenAction =
	/** `notice` says what the link named that no longer exists. `room` is null
	 *  when no key can be built for it (no daemon known, or a malformed id). */
	| {
			kind: "jump";
			room: RoomKey | null;
			harness: HarnessKey | null;
			notice: "roomGone" | "harnessGone" | null;
	  }
	/** Focus the room — `unarchiveRoom` reopens it first when archived,
	 *  and only focuses it when it is already open. */
	| { kind: "focus"; room: RoomKey }
	| { kind: "newRoom"; folder: string }
	| { kind: "missing"; path: string };

/** The jump target's keys: on the link's daemon, else on `local`. Null when
 *  there is no daemon to name, or the id is malformed (such a room cannot exist). */
function jumpKeys(
	target: Extract<OpenTarget, { kind: "jump" }>,
	local: DaemonId | null,
): { room: RoomKey; harness: HarnessKey | null } | null {
	try {
		const daemon = target.daemon === null ? local : asDaemonId(target.daemon);
		if (daemon === null) return null;
		return {
			room: roomKey(daemon, target.roomId),
			harness: target.harnessId === null ? null : harnessKey(daemon, target.harnessId),
		};
	} catch {
		return null;
	}
}

/** What to do with a resolved request, given the rooms loaded now, the
 *  room on screen and the local daemon's id (null before its first hello).
 *  Everything is looked up by key: a jump on daemon B never matches a room
 *  of daemon A with the same id, and a `room` target (a folder match, which
 *  Rust resolves over the local daemon only) is keyed with `local`.
 *  When several open rooms share the folder and
 *  you are already in one of them, you stay there — `skein .` from a
 *  room's own terminal must never bounce you to a sibling. A match
 *  Rust saw but this list no longer has (closed and deleted in between)
 *  falls through to New room rather than doing nothing. */
export function decideOpen(
	target: OpenTarget,
	rooms: readonly Room[],
	activeRoom: ActiveRoomKey | null,
	local: DaemonId | null,
): OpenAction {
	if (target.kind === "jump") {
		const keys = jumpKeys(target, local);
		const room = keys === null ? undefined : rooms.find((r) => r.key === keys.room);
		if (keys === null || room === undefined) {
			return { kind: "jump", room: keys?.room ?? null, harness: null, notice: "roomGone" };
		}
		const harnessGone =
			keys.harness !== null && !room.harnesses.some((h) => h.key === keys.harness);
		return {
			kind: "jump",
			room: keys.room,
			harness: keys.harness,
			notice: harnessGone ? "harnessGone" : null,
		};
	}
	if (target.kind !== "room") return target;
	const known =
		local === null
			? []
			: target.roomIds
					.map((id) => roomKey(local, id))
					.filter((key) => rooms.some((r) => r.key === key));
	if (activeRoom !== null && activeRoom !== "" && known.includes(activeRoom)) {
		return { kind: "focus", room: activeRoom };
	}
	const first = known[0];
	if (first !== undefined) return { kind: "focus", room: first };
	return { kind: "newRoom", folder: target.folder };
}

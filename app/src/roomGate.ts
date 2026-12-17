// #842: the missing-folder and repo-mismatch gates are the daemon's verdict,
// carried on the room record (`Room.gate`). The webview decides nothing: the
// two id sets its consumers read are derived from the projected rooms.

import { invoke } from "@tauri-apps/api/core";
import { type RoomKey, splitRoomKey } from "./daemonKeys.ts";
import type { Room, RoomGate } from "./roomTypes.ts";

export interface GatedRooms {
	missing: Set<RoomKey>;
	mismatched: Set<RoomKey>;
}

/** The keys of the open rooms the daemon gated, by reason. Archived rooms are
 *  never rendered, so a stale gate on one is ignored. Pure. */
export function gatedRooms(rooms: readonly Room[]): GatedRooms {
	const missing = new Set<RoomKey>();
	const mismatched = new Set<RoomKey>();
	for (const r of rooms) {
		if (r.archived) continue;
		if (r.gate === "missingFolder") missing.add(r.key);
		else if (r.gate === "repoMismatch") mismatched.add(r.key);
	}
	return { missing, mismatched };
}

/** Why `rooms_confirm_same_repo` changed nothing, in words for the user, or
 *  null for an error the user cannot act on. */
export function confirmRefusalNotice(err: unknown): string | null {
	const text = (err instanceof Error ? err.message : String(err ?? "")).trim();
	if (text.includes("not_storable")) {
		return "the folder is not a usable repository (no commits, or a shallow clone), so the room stays blocked";
	}
	if (text.includes("folder_missing")) {
		return "the folder is missing, so the room stays blocked";
	}
	return null;
}

/** Ask the daemon to re-judge a room's folder. Resolves to the resulting gate. */
export const recheckGate = (room: RoomKey): Promise<RoomGate | null> => {
	const { daemon, roomId } = splitRoomKey(room);
	return invoke<RoomGate | null>("rooms_recheck_gate", { roomId, daemon });
};

/** "It's the same repo": the daemon stores the folder's identity and lifts the
 *  gate, or rejects (`not_storable`, `folder_missing`, `unknown_room`). */
export const confirmSameRepo = (room: RoomKey): Promise<RoomGate | null> => {
	const { daemon, roomId } = splitRoomKey(room);
	return invoke<RoomGate | null>("rooms_confirm_same_repo", { roomId, daemon });
};

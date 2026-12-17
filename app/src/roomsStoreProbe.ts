// The non-React halves of useRoomsStore (#459 split of #19): the wire shape
// of `db_load_rooms` (#167) and the stored-session probe. Folder and repo
// judgements are the daemon's since #842 (`Room.gate`).

import { invoke } from "@tauri-apps/api/core";
import { daemonOfHarness } from "./daemonKeys.ts";
import { isOpencodeV2 } from "./harnessCmd.ts";
import type { Harness, WireRoom } from "./types.ts";

/** Wire shape of `db_load_rooms` (#167): the rooms that parsed plus
 *  any rows the backend quarantined instead of failing the load.
 *  `backupRooms` arrives only when the live table was empty but the
 *  skein.db.bak snapshot still holds rooms. */
export interface DbLoadOutcome {
	rooms: WireRoom[];
	skipped: { id: string; error: string }[];
	backupRooms?: number;
	/** Event seq the rooms reflect: every rooms-changed at or below it is in. */
	seq?: number;
}

// Chapter 5 phase 4: drop any stored sessionId that no longer
// exists on disk before the daemon's resume argv uses it. claude --resume <id>
// or opencode --session <id> against a deleted conversation
// would either error or attach to nothing useful; falling back
// to picker / --continue is the safer default.
//
// Errors from the existence checks are conservative: keep the
// id (return true). The follow-up resume might fail noisily,
// but at least we don't drop a legitimate id over a transient
// rusqlite or fs hiccup.
export async function stillExists(h: Harness): Promise<boolean> {
	if (!h.sessionId) return true;
	const daemon = daemonOfHarness(h.key);
	try {
		if (h.kind === "claude") {
			return await invoke<boolean>("claude_session_exists", { daemon, id: h.sessionId });
		}
		if (h.kind === "opencode") {
			// #679: a recorded-v2 harness counts an id in either opencode table
			// (the spawn does the exact check and explains a v1-only id);
			// everything else is probed in v1's `session`.
			const args = isOpencodeV2(h.opencodeVersion)
				? { daemon, id: h.sessionId, v2: true }
				: { daemon, id: h.sessionId };
			return await invoke<boolean>("opencode_session_exists", args);
		}
		if (h.kind === "hermes") {
			return await invoke<boolean>("hermes_session_exists", {
				daemon,
				id: h.sessionId,
				profile: h.hermesProfile ?? null,
			});
		}
	} catch (err) {
		console.warn(`[skein] ${h.kind} session_exists failed for ${h.sessionId}:`, err);
		return true;
	}
	return true;
}

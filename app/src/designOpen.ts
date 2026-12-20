// designOpen — open an absolute .html path in a room's Design harness (#875).
//
// Same shape as filesControl's `openInRoomFiles` (#873): a plain function
// plus an App-level handler seam (`setOpenInDesignHandler`, set by
// useOpenInDesign) that owns rooms state. No pane registry is needed: the
// design body reads `Harness.designEntry` when it mounts.

import { invoke } from "@tauri-apps/api/core";
import { daemonOfRoom, type RoomKey } from "./daemonKeys.ts";

export interface OpenInDesignHandler {
	/** The root the chosen design harness resolves its entry against. */
	rootOf(roomId: RoomKey): string | undefined;
	/** Find/create the room's Design harness, point it at `rel`, focus it. */
	open(roomId: RoomKey, rel: string): Promise<boolean>;
}
let handler: OpenInDesignHandler | null = null;

/** App-level registration (useOpenInDesign); pass null on unmount. */
export function setOpenInDesignHandler(h: OpenInDesignHandler | null): void {
	handler = h;
}

/** Open the absolute `absPath` in room `roomId`'s Design harness (creating
 *  one if needed) and focus it. Resolves true once handed over, false when
 *  the caller should open it elsewhere: not a file inside the room folder,
 *  no room/cwd, or no handler. */
export async function openInRoomDesign(roomId: RoomKey, absPath: string): Promise<boolean> {
	if (!handler) return false;
	const h = handler;
	const root = h.rootOf(roomId);
	if (!root) return false;
	const daemon = daemonOfRoom(roomId);
	const rel = await invoke<string | null>("files_path_in_room", { daemon, root, path: absPath });
	if (!rel) return false;
	return h.open(roomId, rel);
}

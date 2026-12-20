// filesControl — open an absolute path in a room's Files harness (#873).
//
// `openInRoomFiles` is a plain function so any caller can use it without
// React props: the terminal path click (#873) now, `skein <file>` / file
// links (#399) later. Two module-level seams make that work:
//   - the App-level handler (`setOpenInFilesHandler`, set by useOpenInFiles)
//     that owns rooms state: find/create the Files harness, focus it;
//   - a per-harness pane registry (same shape as designControl's), filled
//     by a mounted FilesBody. A freshly created harness is not mounted yet,
//     so an open for an unregistered pane parks as a pending open and runs
//     when the pane registers (latest wins).

import { invoke } from "@tauri-apps/api/core";
import { daemonOfRoom, type HarnessKey, type RoomKey } from "./daemonKeys.ts";
import type { Harness, Room } from "./types.ts";

/** What a mounted FilesBody implements. `rel` is "/"-separated, relative to
 *  the harness root; the pane navigates the tree to its folder and opens it. */
export interface FilesPaneApi {
	openPath(rel: string): void;
}

const panes = new Map<HarnessKey, FilesPaneApi>();
const pending = new Map<HarnessKey, string>();

/** Register a mounted pane; consumes a pending open for it. Returns a disposer. */
export function registerFilesPane(harnessId: HarnessKey, api: FilesPaneApi): () => void {
	panes.set(harnessId, api);
	const queued = pending.get(harnessId);
	if (queued !== undefined) {
		pending.delete(harnessId);
		api.openPath(queued);
	}
	return () => {
		if (panes.get(harnessId) === api) panes.delete(harnessId);
	};
}

/** Open `rel` in the harness's pane now, or park it until the pane mounts
 *  (latest wins). */
export function requestFilesOpen(harnessId: HarnessKey, rel: string): void {
	const pane = panes.get(harnessId);
	if (pane) pane.openPath(rel);
	else pending.set(harnessId, rel);
}

/** Test seam: forget every pane and pending open. */
export function resetFilesControl(): void {
	panes.clear();
	pending.clear();
}

/** The room's Files harness: the active one when it is a files harness,
 *  else the first. By kind, not `!pty` — the design kind is non-PTY too. */
export function pickFilesHarness(
	room: Pick<Room, "harnesses" | "activeHarnessId">,
): Harness | null {
	const files = room.harnesses.filter((h) => h.kind === "files");
	return files.find((h) => h.id === room.activeHarnessId) ?? files[0] ?? null;
}

/** `root` + "/"-separated `rel`, in root's own separator style, so the
 *  result equals the path FileTree builds for the same file (buffer key). */
export function joinRootRel(root: string, rel: string): string {
	if (!rel) return root;
	const sep = root.includes("\\") && !root.includes("/") ? "\\" : "/";
	const trimmed = root.replace(/[\\/]+$/, "");
	return `${trimmed}${sep}${rel.replace(/\//g, sep)}`;
}

/** Parent directory of a "/"-separated rel ("" for a top-level file). */
export function parentOfRel(rel: string): string {
	const i = rel.lastIndexOf("/");
	return i < 0 ? "" : rel.slice(0, i);
}

/** Leaf name of a "/"-separated rel. */
export function leafOfRel(rel: string): string {
	return rel.slice(rel.lastIndexOf("/") + 1);
}

export interface OpenInFilesHandler {
	/** The room's folder, read from live rooms state. */
	rootOf(roomId: RoomKey): string | undefined;
	/** Find/create the room's Files harness, focus it, hand it `rel`. */
	open(roomId: RoomKey, rel: string): Promise<boolean>;
}
let handler: OpenInFilesHandler | null = null;

/** App-level registration (useOpenInFiles); pass null on unmount. */
export function setOpenInFilesHandler(h: OpenInFilesHandler | null): void {
	handler = h;
}

/** Open the absolute `absPath` in room `roomId`'s Files harness (creating
 *  one if needed) and focus it. Resolves true once handed to a Files
 *  harness, false when the caller should open it externally: not a file
 *  inside the room folder, no room/cwd, or no handler. */
export async function openInRoomFiles(roomId: RoomKey, absPath: string): Promise<boolean> {
	if (!handler) return false;
	const h = handler;
	const root = h.rootOf(roomId);
	if (!root) return false;
	const daemon = daemonOfRoom(roomId);
	const rel = await invoke<string | null>("files_path_in_room", { daemon, root, path: absPath });
	if (!rel) return false;
	return h.open(roomId, rel);
}

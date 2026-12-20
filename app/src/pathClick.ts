// What a click on a terminal path link should do, from its modifiers (#873).
// Pure, so it tests without a DOM. The platform modifier is Cmd on macOS and
// Ctrl elsewhere, like the rest of Skein; adding Shift sends the path to the
// room's Files harness instead of the OS default app. #875: an in-room
// .html/.htm file goes to the Design harness instead (`inRoomTarget`).

export type PathClickAction = "files" | "external";

export function pathClickAction(
	event: { metaKey: boolean; ctrlKey: boolean; shiftKey: boolean },
	isMac: boolean,
): PathClickAction | null {
	const mod = isMac ? event.metaKey : event.ctrlKey;
	if (!mod) return null;
	return event.shiftKey ? "files" : "external";
}

/** True when an `open_terminal_path` rejection is the daemon-side `local_only` refusal. */
export function isLocalOnlyRefusal(err: unknown): boolean {
	const text = err instanceof Error ? err.message : typeof err === "string" ? err : "";
	return text.startsWith("local_only");
}

export const REMOTE_PATH_NOTICE =
	"This file is on another host and can only be opened inside its room";

export type InRoomResult = "pending" | "opened" | "declined";
export type PathClickStep = "try-in-room" | "done" | "external" | "notice";

/** What to do next for a click on a path link (#991). `remote` = the room is
 *  on another host: the OS opener is never used, both chords open in the
 *  room, and a decline (or error, which counts as declined) is a notice.
 *  Local rooms: Cmd/Ctrl opens externally, Shift tries in-room first and
 *  falls back to external. `inRoom` is "pending" before the in-room attempt. */
export function pathClickStep(
	action: PathClickAction,
	remote: boolean,
	inRoom: InRoomResult,
): PathClickStep {
	if (inRoom === "opened") return "done";
	if (inRoom === "declined") return remote ? "notice" : "external";
	if (remote || action === "files") return "try-in-room";
	return "external";
}

/** Where an in-room file opened with the Shift chord goes (#875): "design"
 *  for .html/.htm, else "files". Mirrors the extension rule of
 *  crates/skein-daemon/src/design/entries.rs:138 (`list_html_entries`):
 *  case-insensitive, and a bare `.html` dotfile has no extension. */
export function inRoomTarget(path: string): "design" | "files" {
	const leaf = path.slice(Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1);
	const dot = leaf.lastIndexOf(".");
	if (dot <= 0) return "files";
	const ext = leaf.slice(dot + 1).toLowerCase();
	return ext === "html" || ext === "htm" ? "design" : "files";
}

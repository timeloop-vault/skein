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

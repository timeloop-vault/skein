// What a click on a terminal path link should do, from its modifiers (#873).
// Pure, so it tests without a DOM. The platform modifier is Cmd on macOS and
// Ctrl elsewhere, like the rest of Skein; adding Shift sends the path to the
// room's Files harness instead of the OS default app.

export type PathClickAction = "files" | "external";

export function pathClickAction(
	event: { metaKey: boolean; ctrlKey: boolean; shiftKey: boolean },
	isMac: boolean,
): PathClickAction | null {
	const mod = isMac ? event.metaKey : event.ctrlKey;
	if (!mod) return null;
	return event.shiftKey ? "files" : "external";
}

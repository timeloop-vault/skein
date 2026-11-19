// #808: per-harness registry of mounted terminals' FrameViews, for the
// "Redraw terminal" palette item. Registered for the life of the mount (not
// only while the PTY is live), so an exited pane that is still attached can be
// redrawn. Whether the terminal is in frames mode is asked live, because the
// view only learns it after its first frame.

import type { FrameView } from "./terminalFrames.ts";

type RedrawTarget = Pick<FrameView, "isFrames" | "requestRedraw">;

const targets = new Map<string, RedrawTarget>();

/** Returns the unregister function; it only removes its own registration. */
export function registerRedrawTarget(harnessId: string, view: RedrawTarget): () => void {
	targets.set(harnessId, view);
	return () => {
		if (targets.get(harnessId) === view) targets.delete(harnessId);
	};
}

/** True when the harness has a mounted terminal that is in frames mode. */
export function canRedraw(harnessId: string): boolean {
	return targets.get(harnessId)?.isFrames() === true;
}

/** Asks the daemon for a full redraw frame; false when nothing could be asked. */
export function redrawTerminal(harnessId: string): boolean {
	const view = targets.get(harnessId);
	if (!view?.isFrames()) return false;
	view.requestRedraw();
	return true;
}

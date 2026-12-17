// #808: per-harness registry of mounted terminals' FrameViews, for the
// "Redraw terminal" palette item. Registered for the life of the mount (not
// only while the PTY is live), so an exited pane that is still attached can be
// redrawn; a pane with no PTY (its start failed) is registered but cannot.

import type { HarnessKey } from "./daemonKeys.ts";
import type { FrameView } from "./terminalFrames.ts";

type RedrawTarget = Pick<FrameView, "canRedraw" | "requestRedraw">;

const targets = new Map<HarnessKey, RedrawTarget>();

/** Returns the unregister function; it only removes its own registration. */
export function registerRedrawTarget(harnessId: HarnessKey, view: RedrawTarget): () => void {
	targets.set(harnessId, view);
	return () => {
		if (targets.get(harnessId) === view) targets.delete(harnessId);
	};
}

/** True when the harness has a mounted terminal that can send the request. */
export function canRedraw(harnessId: HarnessKey): boolean {
	return targets.get(harnessId)?.canRedraw() ?? false;
}

/** Asks the daemon for a full redraw frame; false when nothing was sent. */
export function redrawTerminal(harnessId: HarnessKey): boolean {
	return targets.get(harnessId)?.requestRedraw() ?? false;
}

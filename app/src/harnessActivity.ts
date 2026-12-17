// The webview's view of "what is this harness doing right now?" (epic #50).
//
// Since #732 the daemon's `PhaseService` is the authority; this is a mirror
// of its `skein://harness-phase` stream (`phaseMirror.ts`). Reads and
// subscriptions are served from the mirror. The client-only inputs the
// daemon cannot see (keystrokes, a submitted prompt, a launch hook) are
// forwarded to it; it hears adapter events, PTY output, spawn and exit
// itself. Pure derivation (labels, status) lives in
// harnessActivityLabels.ts, the hooks in useHarnessActivity.ts.

import type { HarnessKey } from "./daemonKeys.ts";
import type { ActivityPhase, HarnessActivity, TransitionListener } from "./harnessActivityTypes.ts";
import { sendPhaseInput } from "./phaseInput.ts";
import { phaseMirror } from "./phaseMirror.ts";

export type { RoomHarnessRef, StatusLabelOptions } from "./harnessActivityLabels.ts";
export {
	activityToStatus,
	aggregateRoomStatus,
	delegationSummary,
	effectiveStatus,
	harnessDisplayStatus,
	higherPriorityStatus,
	statusLabel,
	stillRunningSummary,
} from "./harnessActivityLabels.ts";
export type {
	ActivityPhase,
	HarnessActivity,
	TransitionListener,
	TransitionSource,
} from "./harnessActivityTypes.ts";
export { TRANSITION_SOURCE } from "./harnessActivityTypes.ts";
export {
	useHarnessActivity,
	usePermissionHarnessIds,
	useRoomActivity,
} from "./useHarnessActivity.ts";

export const harnessActivity = {
	// Client-only inputs: forwarded to the daemon, no local state.
	recordInput(id: HarnessKey, data: string, opts?: { emptyComposer?: boolean }): void {
		sendPhaseInput(id, { kind: "input", data, emptyComposer: opts?.emptyComposer ?? false });
	},

	muteInducedOutput(id: HarnessKey): void {
		sendPhaseInput(id, { kind: "muteInducedOutput" });
	},

	/// Claude's SessionStart hook reached the webview.
	noteLaunchSignal(id: HarnessKey): void {
		sendPhaseInput(id, { kind: "launchSignal" });
	},

	sessionSwitched(id: HarnessKey, source: "clear" | "resume" | "fork" | "startup"): void {
		sendPhaseInput(id, { kind: "sessionSwitched", switch: source });
	},

	get(id: HarnessKey): HarnessActivity | null {
		return phaseMirror.get(id);
	},

	/// Every harness key mapped to its phase; a key the daemon does not know
	/// is absent.
	phaseSnapshot(): Record<HarnessKey, ActivityPhase> {
		const phases: Record<HarnessKey, ActivityPhase> = {};
		for (const id of phaseMirror.ids()) {
			const a = phaseMirror.get(id);
			if (a) phases[id] = a.phase;
		}
		return phases;
	},

	subscribe(id: HarnessKey, cb: () => void): () => void {
		return phaseMirror.subscribe(id, cb);
	},

	/// Subscribe to every phase transition across every harness:
	/// `(key, from, to, source)`. Returns an unsubscribe.
	subscribeTransitions(cb: TransitionListener): () => void {
		return phaseMirror.subscribeTransitions(cb);
	},
};

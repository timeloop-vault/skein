// The wire shapes of the daemon's `skein://harness-phase` update, split out of
// phaseMirror.ts (#986) so the mirror stays under the module size limit.

import type { BackgroundTaskEntry } from "./backgroundTasks.ts";
import type { ActivityPhase, HarnessActivity, TransitionSource } from "./harnessActivityTypes.ts";
import type { SubagentEntry } from "./subagents.ts";

export const HARNESS_PHASE_EVENT = "skein://harness-phase";

/// One phase change the daemon reports in an update, oldest first (the wire
/// form: `harnessId` is the daemon's bare id; listeners get a `HarnessKey`).
export interface PhaseTransition {
	harnessId: string;
	from: ActivityPhase;
	to: ActivityPhase;
	source: TransitionSource;
	atMs: number;
	hasUserInput: boolean;
}

/// Mirror of `PhaseUpdate` in skein-daemon `harness_phase/stream.rs`.
export interface PhaseUpdate {
	/// Top-level on every event the app forwards (#985); absent on a snapshot
	/// reply, which `applySnapshot` tags. An untagged update is dropped.
	daemon?: string;
	seq: number;
	harnessId: string;
	roomId: string;
	/// `null`: the harness was forgotten.
	view: HarnessActivity | null;
	subagents: SubagentEntry[];
	backgroundTasks: BackgroundTaskEntry[];
	transitions: PhaseTransition[];
	delegationArmed: boolean;
}

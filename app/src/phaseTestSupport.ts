// Test helpers for code that reads the phase mirror (#732): build a
// `PhaseUpdate` and apply it, the way the daemon's stream would.

import type { BackgroundTaskEntry } from "./backgroundTasks.ts";
import { type DaemonId, type HarnessKey, harnessKey, splitHarnessKey } from "./daemonKeys.ts";
import type { ActivityPhase, HarnessActivity, TransitionSource } from "./harnessActivityTypes.ts";
import { applyUpdate, type PhaseTransition, type PhaseUpdate } from "./phaseMirror.ts";
import type { SubagentEntry } from "./subagents.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

export type WireActivity = HarnessActivity;

let seq = 0;

export function wireActivity(phase: ActivityPhase, over: Partial<WireActivity> = {}): WireActivity {
	return {
		phase,
		phaseSince: 0,
		spawnedAt: 0,
		hasUserInput: false,
		permissionTool: null,
		permissionAgentType: null,
		question: false,
		delegatedCount: 0,
		lastTurnSignal: null,
		lastSubmitAt: null,
		...over,
	};
}

/// A full `HarnessActivity`, for pure-function tests.
export function mkActivity(
	phase: ActivityPhase,
	over: Partial<HarnessActivity> = {},
): HarnessActivity {
	return wireActivity(phase, over);
}

export function subagentEntry(agentId: string, over: Partial<SubagentEntry> = {}): SubagentEntry {
	return { agentId, agentType: null, description: null, startedAt: 1, fromAttach: false, ...over };
}

export function taskEntry(
	taskId: string,
	over: Partial<BackgroundTaskEntry> = {},
): BackgroundTaskEntry {
	return {
		taskId,
		kind: "bash",
		description: null,
		command: null,
		timeoutMs: null,
		persistent: false,
		agentId: null,
		startedAt: 1,
		fromAttach: false,
		overdue: false,
		overdueReported: false,
		...over,
	};
}

export function transitionOf(
	harnessId: string,
	from: ActivityPhase,
	to: ActivityPhase,
	source: TransitionSource = "test",
): PhaseTransition {
	return { harnessId, from, to, source, atMs: 0, hasUserInput: false };
}

/// An update with the next global seq, from `TEST_DAEMON` unless `over.daemon`
/// says otherwise. `view: null` forgets the harness. `id` is the bare wire id.
export function phaseUpdate(id: string, over: Partial<PhaseUpdate> = {}): PhaseUpdate {
	return {
		daemon: TEST_DAEMON,
		seq: ++seq,
		harnessId: id,
		roomId: "room",
		view: wireActivity("waiting"),
		subagents: [],
		backgroundTasks: [],
		transitions: [],
		delegationArmed: false,
		...over,
	};
}

/// Put a harness in `phase` in the mirror, replacing its record and lists.
export function mirrorSet(
	key: HarnessKey,
	phase: ActivityPhase,
	over: Partial<WireActivity> = {},
	extra: Partial<PhaseUpdate> = {},
): void {
	const { daemon, harnessId } = splitHarnessKey(key);
	applyUpdate(phaseUpdate(harnessId, { daemon, view: wireActivity(phase, over), ...extra }));
}

/// Remove a harness from the mirror, as a daemon "forgotten" update does.
export function mirrorForget(key: HarnessKey): void {
	const { daemon, harnessId } = splitHarnessKey(key);
	applyUpdate(phaseUpdate(harnessId, { daemon, view: null }));
}

/// The key of bare id `id` on `TEST_DAEMON` (or `daemon`), as the mirror keys it.
export function hk(id: string, daemon: DaemonId = TEST_DAEMON): HarnessKey {
	return harnessKey(daemon, id);
}

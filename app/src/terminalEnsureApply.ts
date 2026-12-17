// What a terminal mount does with `harness_ensure_running`'s result, and what
// it forgets on unmount (#731). Split out of useTerminalSpawn.ts (400-line cap).

import { claudeVersionStore } from "./claudeVersionStore.ts";
import type { HarnessKey } from "./daemonKeys.ts";
import type { EnsureResult } from "./harnessEnsure.ts";
import { isNewProcess } from "./processFreshness.ts";
import { spawnOutcome } from "./ptySpawnOutcome.ts";
import { shellClaim } from "./shellClaim.ts";
import { forgetSpawnedProfile, recordSpawnedProfile } from "./spawnedEnvProfile.ts";
import { startupAdoption } from "./startupAdoption.ts";

export interface ApplyEnsure {
	result: EnsureResult;
	harnessKey: HarnessKey;
	/** Taken before the call: rows older than this are not the new process's. */
	spawnStartedAt: number;
}

/** Hands the daemon's answer to the view-side stores. The spawn time is the
 *  daemon's `spawnedAtMs` whether or not this call started the process (#848:
 *  a restart is carried out by the daemon's reconcile, so the remounted view
 *  only attaches, yet rows older than the spawn are not the new process's).
 *  Without it: a started process uses the time taken before the call, a
 *  re-attach keeps every row as its own (0). Only a process this call started
 *  voids the startup adoption. Returns what the adapters need, including
 *  `freshProcess` (#851: the first view attach of this process by its
 *  `spawnedAtMs`, not `started`, which is false for a daemon-spawned one) and
 *  the spawn time to use downstream. */
export function applyEnsureResult(a: ApplyEnsure): {
	sidecarGeneration: number | undefined;
	port: number | undefined;
	freshProcess: boolean;
	spawnedAtMs: number;
} {
	const { result, harnessKey } = a;
	const freshProcess = isNewProcess(harnessKey, result);
	const fallback = result.started ? a.spawnStartedAt : 0;
	claudeVersionStore.markSpawned(harnessKey, result.spawnedAtMs ?? fallback); // #491, #848
	if (result.started) {
		startupAdoption.forget(harnessKey); // #539: a new process voids the old one's candidates
	}
	// #755: the daemon already wrote the session id and the opencode version
	// into the record at spawn, so nothing is written back from the result.
	const outcome = spawnOutcome(result);
	recordSpawnedProfile(harnessKey, result.envProfile ?? null);
	// #677: v2 attaches by sidecar generation, so `port` is undefined there.
	return {
		sidecarGeneration: outcome.sidecarGeneration,
		port: outcome.port,
		freshProcess,
		spawnedAtMs: result.spawnedAtMs ?? a.spawnStartedAt,
	};
}

/** The per-harness view state dropped on every unmount; a mount re-records it. */
export function forgetViewState(harnessKey: HarnessKey): void {
	shellClaim.forget(harnessKey);
	startupAdoption.forget(harnessKey); // #539
	forgetSpawnedProfile(harnessKey); // #615
}

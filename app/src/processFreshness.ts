// Is the process an ensure result describes new to this view? (#851)
// Since #759 the daemon usually spawns before any view attaches, so `started`
// is false for a brand-new process. The daemon's `spawnedAtMs` names the
// process on every ensure of it, so a change in it means a new process. The
// map outlives view unmounts on purpose: a restart remounts the view, which is
// exactly when this must say true.

import type { HarnessKey } from "./daemonKeys.ts";
import type { EnsureResult } from "./harnessEnsure.ts";

const lastSpawnedAt = new Map<HarnessKey, number>();

/** True the first time the view sees this process. An older daemon sends no
 *  `spawnedAtMs`; then `started` is all there is. */
export function isNewProcess(
	harnessId: HarnessKey,
	result: Pick<EnsureResult, "started" | "spawnedAtMs">,
): boolean {
	const at = result.spawnedAtMs;
	if (typeof at !== "number") return result.started;
	if (lastSpawnedAt.get(harnessId) === at) return false;
	lastSpawnedAt.set(harnessId, at);
	return true;
}

/** Test helper: drop everything. */
export function resetProcessFreshness(): void {
	lastSpawnedAt.clear();
}

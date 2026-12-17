// One patch after another (#758 batch 3). `patchHarness` retries a stale
// revision a bounded number of times and every success bumps the room's
// revision, so patches of one room started together can exhaust the retries.
// A failure is warned and does not stop the rest.

import type { HarnessKey, RoomKey } from "./daemonKeys.ts";

export interface HarnessPatchJob {
	room: RoomKey;
	harness: HarnessKey;
	envProfile: string;
}

export async function patchSequentially(
	jobs: readonly HarnessPatchJob[],
	patch: (job: HarnessPatchJob) => Promise<unknown>,
	warn: (err: unknown) => void,
): Promise<void> {
	for (const job of jobs) {
		try {
			await patch(job);
		} catch (err) {
			warn(err);
		}
	}
}

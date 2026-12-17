// #758 batch 3: a harness the daemon adds reaches the rooms state only on
// `skein://rooms-changed`, which is not ordered against the command's reply.
// Callers that use the new id right away (switch to it, open a file in it)
// wait here, bounded, for the record to show up. No local echo.

import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import type { Room } from "./types.ts";

export interface WaitDeps {
	sleep: (ms: number) => Promise<void>;
	now: () => number;
}

export const defaultWaitDeps: WaitDeps = {
	sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
	now: () => Date.now(),
};

export const HARNESS_WAIT_MS = 3000;
const POLL_MS = 25;

/** Resolves true once `getRooms()` holds the harness, false after `timeoutMs`. */
export async function waitForHarness(
	getRooms: () => Room[],
	room: RoomKey,
	harness: HarnessKey,
	timeoutMs: number = HARNESS_WAIT_MS,
	deps: WaitDeps = defaultWaitDeps,
): Promise<boolean> {
	const has = () =>
		getRooms()
			.find((r) => r.key === room)
			?.harnesses.some((h) => h.key === harness) ?? false;
	const deadline = deps.now() + timeoutMs;
	while (!has()) {
		if (deps.now() >= deadline) return false;
		await deps.sleep(POLL_MS);
	}
	return true;
}

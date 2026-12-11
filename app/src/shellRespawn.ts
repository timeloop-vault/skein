// Enter on an exited pane whose record already stores that same shell launch
// (#932): the record does not change, so the mount key does not either and
// nothing would remount or spawn. A pending request carries a gen that joins
// the mount key (a remount) and the argv the next ensure sends as `runShell`,
// which makes the daemon start the shell. Consumed once.

import { useSyncExternalStore } from "react";
import { mountKeyFor } from "./harnessMounts.ts";
import type { Harness } from "./types.ts";

interface Pending {
	gen: number;
	argv: string[] | undefined;
}

const state = new Map<string, Pending>();
const listeners = new Set<() => void>();

const notify = () => {
	for (const l of listeners) l();
};

/** True when applying the shell launch would leave the mount key unchanged. */
export function needsShellRespawn(
	h: Pick<Harness, "id" | "restartGen" | "launch">,
	argv: string[],
): boolean {
	return mountKeyFor(h) === mountKeyFor({ ...h, launch: { mode: "shell", argv } });
}

/** Asks for a fresh shell: bumps the gen (so the view remounts) and stores argv. */
export function requestShellRespawn(harnessId: string, argv: string[]): void {
	const prev = state.get(harnessId);
	if (prev?.argv) return; // a double Enter before the remount: one shell only
	state.set(harnessId, { gen: (prev?.gen ?? 0) + 1, argv });
	notify();
}

/** The pending argv, once; a later plain remount gets undefined. The gen stays. */
export function takeShellRespawn(harnessId: string): string[] | undefined {
	const cur = state.get(harnessId);
	if (!cur?.argv) return undefined;
	state.set(harnessId, { gen: cur.gen, argv: undefined });
	return cur.argv;
}

export const shellRespawnGen = (harnessId: string): number => state.get(harnessId)?.gen ?? 0;

const subscribe = (cb: () => void) => {
	listeners.add(cb);
	return () => {
		listeners.delete(cb);
	};
};

export function useShellRespawnGen(harnessId: string): number {
	return useSyncExternalStore(subscribe, () => shellRespawnGen(harnessId));
}

/** The terminal's mount key with the respawn gen folded in (gen 0 = unchanged). */
export const mountKeyWithGen = (key: string, gen: number): string =>
	gen === 0 ? key : `${key}:r${gen}`;

/** Test-only reset. */
export function resetShellRespawn(): void {
	state.clear();
}

// Over-limit marks (#368, #845): a harness is over when its latest-turn context
// size reaches ITS limit (a per-agent rule, else the global threshold).
// Snapshots are booleans/numbers so useSyncExternalStore sees a stable value.

import { useSyncExternalStore } from "react";
import { resolveContextLimit } from "./contextLimits.ts";
import { getContextLimits, subscribeContextLimits } from "./contextLimitsStore.ts";
import { anyOver, isOverLimit } from "./contextSize.ts";
import { getContextThreshold, subscribeContextThreshold } from "./contextThresholdStore.ts";
import type { HarnessKey } from "./daemonKeys.ts";
import { getHarnessContextSize, subscribeContextSizes } from "./useHarnessContextSizes.ts";

export interface ContextHarnessRef {
	key: HarnessKey;
	agent?: string | undefined;
}

function subscribeAll(cb: () => void): () => void {
	const subs = [
		subscribeContextSizes(cb),
		subscribeContextThreshold(cb),
		subscribeContextLimits(cb),
	];
	return () => {
		for (const u of subs) u();
	};
}

function limitFor(agent: string | undefined): number | null {
	return resolveContextLimit(agent, getContextLimits(), getContextThreshold());
}

export function useHarnessOverLimit(harness: ContextHarnessRef): boolean {
	return useSyncExternalStore(subscribeAll, () =>
		isOverLimit(getHarnessContextSize(harness.key), limitFor(harness.agent)),
	);
}

export function useAnyHarnessOverLimit(harnesses: readonly ContextHarnessRef[]): boolean {
	return useSyncExternalStore(subscribeAll, () =>
		anyOver(harnesses, getHarnessContextSize, limitFor),
	);
}

/** The limit that applies to a harness running `agent` (null = off). */
export function useHarnessContextLimit(agent: string | undefined): number | null {
	return useSyncExternalStore(subscribeAll, () => limitFor(agent));
}

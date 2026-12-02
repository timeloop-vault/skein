// Mirror of SpawnSettings.contextLimits (#843), fed by `publishSpawnSettings`.
// Rust owns the value; this lets the Settings panel keep it across its own save
// and lets the over-limit marks (#845) subscribe to it.

import type { ContextLimitRule } from "./contextLimits.ts";

let limits: ContextLimitRule[] = [];
let key = "[]";
const listeners = new Set<() => void>();

export function setContextLimits(value: ContextLimitRule[] | null | undefined): void {
	const next = value ?? [];
	// The array is replaced on every settings publish: notify on content only.
	const nextKey = JSON.stringify(next);
	if (nextKey === key) return;
	limits = next;
	key = nextKey;
	for (const l of listeners) l();
}

export function getContextLimits(): ContextLimitRule[] {
	return limits;
}

export function subscribeContextLimits(cb: () => void): () => void {
	listeners.add(cb);
	return () => {
		listeners.delete(cb);
	};
}

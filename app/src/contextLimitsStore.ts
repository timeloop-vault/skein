// Mirror of SpawnSettings.contextLimits (#843), fed by `publishSpawnSettings`.
// Rust owns the value; this lets the Settings panel keep it across its own save.

import type { ContextLimitRule } from "./contextLimits.ts";

let limits: ContextLimitRule[] = [];

export function setContextLimits(value: ContextLimitRule[] | null | undefined): void {
	limits = value ?? [];
}

export function getContextLimits(): ContextLimitRule[] {
	return limits;
}

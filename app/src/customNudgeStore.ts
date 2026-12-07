// Reactive wrapper over the persisted custom nudges (#883), the same
// tiny-store + `useSyncExternalStore` shape as `nudgeStore.ts`. The pure
// list edits live in `customNudges.ts`; `prefs.ts` does the localStorage
// read/write. An edit that changes nothing writes and notifies nobody.

import { useSyncExternalStore } from "react";
import type { CustomNudge } from "./customNudges.ts";
import * as ops from "./customNudges.ts";
import { loadCustomNudges, saveCustomNudges } from "./prefs.ts";

let list: CustomNudge[] = loadCustomNudges();
const listeners = new Set<() => void>();

const emit = (): void => {
	for (const cb of listeners) cb();
};

const commit = (next: CustomNudge[]): void => {
	if (next === list) return;
	list = next;
	saveCustomNudges(list);
	emit();
};

/// The current list, loaded once at module init.
export function getCustomNudges(): CustomNudge[] {
	return list;
}

/// Append a new nudge and return its id.
export function addCustomNudge(label = "New nudge", body = ""): string {
	const id = crypto.randomUUID();
	commit(ops.addCustomNudge(list, { id, label, body }));
	return id;
}

export function updateCustomNudge(
	id: string,
	patch: Partial<Pick<CustomNudge, "label" | "body">>,
): void {
	commit(ops.updateCustomNudge(list, id, patch));
}

export function removeCustomNudge(id: string): void {
	commit(ops.removeCustomNudge(list, id));
}

export function moveCustomNudge(id: string, delta: -1 | 1): void {
	commit(ops.moveCustomNudge(list, id, delta));
}

export function subscribe(cb: () => void): () => void {
	listeners.add(cb);
	return () => {
		listeners.delete(cb);
	};
}

/// React hook: the live list, re-rendering on every change.
export function useCustomNudges(): CustomNudge[] {
	return useSyncExternalStore(subscribe, getCustomNudges);
}

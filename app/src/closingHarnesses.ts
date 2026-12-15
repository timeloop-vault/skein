// Harness ids the client has asked the daemon to close (#758 batch 3).
//
// The close is a daemon command with no local write: the harness leaves the
// rooms state only when the rooms-changed echo arrives. Until then a local
// change to it (a notification bump) makes the legacy sync send a
// `putHarness`, and the daemon's PutHarness on an unknown id ADDS the harness
// back. The sync drops harness-scoped mutations for ids in this registry.
// Goes away with the legacy sync (batch 5).
//
// Pure and dependency-free apart from the mutation type.

import type { RoomMutation } from "./roomMutations.ts";

const closing = new Set<string>();

export function markClosing(harnessId: string): void {
	closing.add(harnessId);
}

export function unmarkClosing(harnessId: string): void {
	closing.delete(harnessId);
}

export function isClosing(harnessId: string): boolean {
	return closing.has(harnessId);
}

/** Forget every id that is not in `present` (the harnesses still in state):
 *  a closed harness has left the rooms state, so its entry is done. */
export function pruneClosing(present: ReadonlySet<string>): void {
	for (const id of closing) {
		if (!present.has(id)) closing.delete(id);
	}
}

/** Test helper. */
export function clearClosing(): void {
	closing.clear();
}

/** Drop the mutations that would write a closing harness; a reorder keeps
 *  its other ids. Same array back when nothing is closing. */
export function dropClosingMutations(mutations: RoomMutation[]): RoomMutation[] {
	if (closing.size === 0) return mutations;
	const out: RoomMutation[] = [];
	for (const m of mutations) {
		switch (m.type) {
			case "putHarness":
				if (closing.has(m.harness.id)) continue;
				break;
			case "removeHarness":
				if (closing.has(m.harnessId)) continue;
				break;
			case "reorderHarnesses": {
				const ids = m.harnessIds.filter((id) => !closing.has(id));
				if (ids.length === m.harnessIds.length) break;
				if (ids.length === 0) continue;
				out.push({ ...m, harnessIds: ids });
				continue;
			}
			default:
				break;
		}
		out.push(m);
	}
	return out;
}

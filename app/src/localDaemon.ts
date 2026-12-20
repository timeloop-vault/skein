// The local daemon's id (#986). The app learns it from the first local
// `daemon-state` carrying a non-null `daemonId` (null until the first hello);
// it is persistent, so it never changes afterwards. Pure store, no Tauri.

import { asDaemonId, type DaemonId } from "./daemonKeys.ts";

export function createLocalDaemonStore() {
	let id: DaemonId | null = null;
	let warned = false;
	return {
		get: (): DaemonId | null => id,
		/**
		 * Remember the id from a local state payload; null and later values are
		 * ignored. A malformed id is ignored with one warning, never thrown: the
		 * caller's connection state update must not depend on it.
		 */
		note(raw: string | null | undefined): void {
			if (id !== null || raw === null || raw === undefined) return;
			try {
				id = asDaemonId(raw);
			} catch {
				if (!warned) {
					warned = true;
					console.warn("[skein] ignoring a malformed local daemon id");
				}
			}
		},
	};
}

export type LocalDaemonStore = ReturnType<typeof createLocalDaemonStore>;

const store = createLocalDaemonStore();
export const localDaemonStore = store;

/**
 * Whether an event's top-level `daemon` names the local daemon. An event with
 * no usable `daemon`, or one arriving before the local id is known, is not
 * accepted (the same as the phase and rooms projections, which drop an
 * untagged event); the snapshot each mirror asks for covers the gap.
 */
export function isLocalDaemonEvent(
	eventDaemon: string | null | undefined,
	local: string | null,
): boolean {
	return local !== null && typeof eventDaemon === "string" && eventDaemon === local;
}

export function localDaemonId(): DaemonId | null {
	return store.get();
}

/**
 * Whether `daemon` is provably another host than this computer's. Only true
 * once the local id is known and differs; an unknown local id keeps the
 * pre-remote behaviour (treated as local), so features that use this
 * computer's disk are refused only on proof.
 */
export function isRemoteDaemon(daemon: string, local: string | null = store.get()): boolean {
	return local !== null && daemon !== local;
}

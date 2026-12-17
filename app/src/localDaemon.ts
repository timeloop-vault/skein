// The local daemon's id (#986). The app learns it from the first local
// `daemon-state` carrying a non-null `daemonId` (null until the first hello);
// it is persistent, so it never changes afterwards. Pure store, no Tauri.

import { asDaemonId, type DaemonId } from "./daemonKeys.ts";

export function createLocalDaemonStore() {
	let id: DaemonId | null = null;
	return {
		get: (): DaemonId | null => id,
		/** Remember the id from a local state payload; null and later values are ignored. */
		note(raw: string | null | undefined): void {
			if (id === null && raw !== null && raw !== undefined) id = asDaemonId(raw);
		},
	};
}

export type LocalDaemonStore = ReturnType<typeof createLocalDaemonStore>;

const store = createLocalDaemonStore();
export const localDaemonStore = store;

export function localDaemonId(): DaemonId | null {
	return store.get();
}

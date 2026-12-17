// The local daemon's id for the boot load (#986): the remembered one, else ask
// the shell, whose `daemonId` is set once the first hello happened. A load
// must never install rooms without an id, so null fails it.

import { invoke } from "@tauri-apps/api/core";
import type { DaemonId } from "./daemonKeys.ts";
import type { DaemonStatePayload } from "./daemonState.ts";
import { localDaemonId, localDaemonStore } from "./localDaemon.ts";

export async function resolveLocalDaemonId(): Promise<DaemonId> {
	const known = localDaemonId();
	if (known !== null) return known;
	const state = await invoke<DaemonStatePayload>("daemon_state");
	if (state.isLocal) localDaemonStore.note(state.daemonId);
	const id = localDaemonId();
	if (id === null) {
		throw new Error("the local daemon has not reported its id yet (no hello); cannot load rooms");
	}
	return id;
}

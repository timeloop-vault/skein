// Tauri boundary of daemonState.ts (#800): listen first, then ask for the
// current state, so a change between the two is not lost (the store drops the
// snapshot when an event came first). Reloads the page on a resync.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { restartMismatchedDaemon } from "./daemonReplace.ts";
import { daemonReplaceDeps } from "./daemonReplaceDeps.ts";
import {
	createDaemonStateStore,
	DAEMON_STATE_EVENT,
	type DaemonState,
	type DaemonStatePayload,
	decideDaemon,
} from "./daemonState.ts";
import { filesRegistry } from "./filesRegistry.ts";
import { localDaemonStore } from "./localDaemon.ts";

export const daemonStateStore = createDaemonStateStore();

/// True when a reload would discard unsaved Files buffers.
export const hasUnsavedBuffers = (): boolean => filesRegistry.anyDirty().length > 0;

export function reloadPage(): void {
	window.location.reload();
}

export function daemonStart(): void {
	invoke<DaemonState>("daemon_start").catch((e) => console.error("[skein] daemon_start failed", e));
}

/// The mismatch banner's "Restart daemon" (daemonReplace.ts). The resulting
/// state arrives through the mirror; a failure shows as a `failed` state.
export function daemonRestartMismatched(v: { daemon: string; app: string }): void {
	restartMismatchedDaemon(daemonReplaceDeps(), v).catch((e) =>
		console.error("[skein] daemon_restart failed", e),
	);
}

let started = false;

/// Start once per page (main.tsx, both windows).
export function startDaemonStateMirror(): void {
	if (started) return;
	started = true;
	daemonStateStore.subscribe(() => {
		const { state, bootGeneration } = daemonStateStore.getSnapshot();
		if (decideDaemon(state, bootGeneration).kind !== "resync") return;
		if (!hasUnsavedBuffers()) reloadPage();
	});
	void (async () => {
		try {
			await listen<DaemonStatePayload>(DAEMON_STATE_EVENT, (e) => {
				if (e.payload.isLocal) localDaemonStore.note(e.payload.daemonId);
				daemonStateStore.event(e.payload);
			});
			const snap = await invoke<DaemonStatePayload>("daemon_state");
			if (snap.isLocal) localDaemonStore.note(snap.daemonId);
			daemonStateStore.snapshot(snap);
		} catch (e) {
			console.error("[skein] daemon state mirror failed to start", e);
		}
	})();
}

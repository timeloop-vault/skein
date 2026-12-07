// The real effects behind daemonReplace.ts (#800): the Tauri commands, the
// in-app confirm and a timer. Imports no app state, so exitGuard.ts and
// daemonStateMirror.ts can both use it.

import { invoke } from "@tauri-apps/api/core";
import { confirmDialog } from "./confirmDialog.ts";
import type { ReplaceDeps } from "./daemonReplace.ts";
import type { DaemonStatus } from "./quitDaemon.ts";

export function daemonReplaceDeps(): ReplaceDeps {
	return {
		status: () => invoke<DaemonStatus>("daemon_status"),
		stop: (reason) => invoke("daemon_stop", { reason }),
		start: () => invoke("daemon_start"),
		restart: () => invoke("daemon_restart"),
		confirm: (opts) => confirmDialog({ ...opts, kind: "warning" }),
		delay: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
		log: (msg, err) => console.error(`[skein] ${msg}`, err),
	};
}

// The app's one accept-status store, wired to the shell (#1210).

import { daemonStateStore } from "../daemonStateMirror.ts";
import { createAcceptStore, onDaemonConnected } from "./acceptStore.ts";
import { acceptSet, acceptStatus, listenAcceptChanged } from "./api.ts";

export const acceptStore = createAcceptStore({
	read: acceptStatus,
	write: acceptSet,
	listenChanged: listenAcceptChanged,
	listenConnected: (cb) => onDaemonConnected(daemonStateStore, cb),
	every: (ms, cb) => {
		const id = setInterval(cb, ms);
		return () => clearInterval(id);
	},
});

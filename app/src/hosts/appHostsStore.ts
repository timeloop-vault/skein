// The app's one hosts store, wired to the shell (#989).

import { listen } from "@tauri-apps/api/event";
import { DAEMON_STATE_EVENT, type DaemonStatePayload } from "../daemonState.ts";
import { hostsList, listenHostsChanged } from "./api.ts";
import { createHostsStore } from "./hostsStore.ts";

export const hostsStore = createHostsStore({
	list: hostsList,
	listenChanged: listenHostsChanged,
	listenState: (cb) => listen<DaemonStatePayload>(DAEMON_STATE_EVENT, (e) => cb(e.payload)),
});

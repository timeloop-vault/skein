// The app's one daemon-links store, wired to the shell (#1110).

import { listen } from "@tauri-apps/api/event";
import { daemonStateStore } from "../daemonStateMirror.ts";
import { localDaemonId } from "../localDaemon.ts";
import { peersList } from "./api.ts";
import { hostsStore } from "./appHostsStore.ts";
import { createPeerLinksStore } from "./peerLinksStore.ts";
import { PEERS_CHANGED_EVENT } from "./peersChanged.ts";

export const peerLinksStore = createPeerLinksStore({
	list: peersList,
	listenChanged: (cb) => listen<unknown>(PEERS_CHANGED_EVENT, (e) => cb(e.payload)),
	hosts: hostsStore,
	local: daemonStateStore,
	localId: localDaemonId,
});

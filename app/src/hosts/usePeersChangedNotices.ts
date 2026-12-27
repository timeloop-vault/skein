// Listens for `skein://peers-changed` (#1110) and pushes a notice toast, so no
// link or rooms switch changes without the user seeing it.

import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import { localDaemonId } from "../localDaemon.ts";
import type { NewToast } from "../toastStack.ts";
import { hostsStore } from "./appHostsStore.ts";
import { PEERS_CHANGED_EVENT, parsePeersChanged, peersToast } from "./peersChanged.ts";

const hostName = (daemonId: string): string | undefined =>
	hostsStore.getSnapshot().hosts.find((h) => h.daemonId === daemonId)?.name;

export function usePeersChangedNotices(pushToast: (entry: NewToast) => void) {
	const pushRef = useRef(pushToast);
	pushRef.current = pushToast;
	useEffect(() => {
		let disposed = false;
		let unlisten: (() => void) | undefined;
		void listen<unknown>(PEERS_CHANGED_EVENT, (e) => {
			const p = parsePeersChanged(e.payload);
			const id = `t_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
			const toast = p && peersToast(p, localDaemonId(), hostName, id);
			if (!toast) return;
			console.info(`[skein] ${toast.message}`);
			pushRef.current(toast);
		}).then((u) => {
			if (disposed) u();
			else unlisten = u;
		});
		return () => {
			disposed = true;
			unlisten?.();
		};
	}, []);
}

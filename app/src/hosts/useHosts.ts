// State of the Settings > Hosts section (#987): the host list from the shell,
// kept fresh by `skein://hosts-changed` (re-list) and `skein://daemon-state`
// (the live connection state of a remote host).

import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { DAEMON_STATE_EVENT, type DaemonStatePayload } from "../daemonState.ts";
import {
	hostsList,
	hostsPair,
	hostsRemove,
	hostsRetry,
	hostsSetEnabled,
	listenHostsChanged,
} from "./api.ts";
import { hostErrorText } from "./hostErrorText.ts";
import { applyDaemonState } from "./hostsModel.ts";
import type { HostView, PairArgs } from "./types.ts";

/// Replaces or appends one host, keeping list order.
function upsert(hosts: HostView[], h: HostView): HostView[] {
	const i = hosts.findIndex((x) => x.daemonId === h.daemonId);
	if (i < 0) return [...hosts, h];
	const out = hosts.slice();
	out[i] = h;
	return out;
}

export function useHosts() {
	const [hosts, setHosts] = useState<HostView[]>([]);
	const [loadError, setLoadError] = useState<string | null>(null);

	const reload = useCallback(async (): Promise<void> => {
		try {
			setHosts(await hostsList());
			setLoadError(null);
		} catch (e) {
			setLoadError(hostErrorText(e));
		}
	}, []);

	useEffect(() => {
		let alive = true;
		const unlisteners: (() => void)[] = [];
		// A listen promise can resolve after unmount: unlisten at once then.
		const keep = (p: Promise<() => void>): void => {
			p.then((un) => {
				if (alive) unlisteners.push(un);
				else un();
			}).catch((e) => console.error("[skein] hosts listener failed", e));
		};
		keep(listenHostsChanged(() => void reload()));
		keep(
			listen<DaemonStatePayload>(DAEMON_STATE_EVENT, (e) => {
				if (alive) setHosts((cur) => applyDaemonState(cur, e.payload));
			}),
		);
		void reload();
		return () => {
			alive = false;
			for (const un of unlisteners) un();
		};
	}, [reload]);

	// Each command rejects with a HostError; the caller shows `hostErrorText`.
	const pair = useCallback(async (args: PairArgs): Promise<HostView> => {
		const h = await hostsPair(args);
		setHosts((cur) => upsert(cur, h));
		return h;
	}, []);

	const setEnabled = useCallback(async (daemonId: string, enabled: boolean): Promise<void> => {
		const h = await hostsSetEnabled(daemonId, enabled);
		setHosts((cur) => upsert(cur, h));
	}, []);

	const remove = useCallback(async (daemonId: string): Promise<void> => {
		await hostsRemove(daemonId);
		setHosts((cur) => cur.filter((h) => h.daemonId !== daemonId));
	}, []);

	const retry = useCallback((daemonId: string): Promise<void> => hostsRetry(daemonId), []);

	return { hosts, loadError, pair, setEnabled, remove, retry };
}

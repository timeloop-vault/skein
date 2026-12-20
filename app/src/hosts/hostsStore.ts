// The one copy of the host list (#987, #989): Settings > Hosts and the rooms
// store (dimmed rooms of an offline host) read the same snapshot, so they can
// never disagree about which host is connected. Kept fresh by
// `skein://hosts-changed` (re-list) and `skein://daemon-state` (the live
// connection state of a remote host). The listeners run while anything is
// subscribed. Plain store, no React; `useHosts` and `useHostRooms` subscribe.

import type { DaemonStatePayload } from "../daemonState.ts";
import { hostErrorText } from "./hostErrorText.ts";
import { applyDaemonState } from "./hostsModel.ts";
import type { HostView } from "./types.ts";

export interface HostsSnapshot {
	hosts: HostView[];
	loadError: string | null;
	/** True once a list came back: before it, `hosts` says nothing about absence. */
	known: boolean;
}

export interface HostsStoreDeps {
	list(): Promise<HostView[]>;
	listenChanged(cb: () => void): Promise<() => void>;
	listenState(cb: (p: DaemonStatePayload) => void): Promise<() => void>;
}

/** Replaces or appends one host, keeping list order. */
export function upsertHost(hosts: HostView[], h: HostView): HostView[] {
	const i = hosts.findIndex((x) => x.daemonId === h.daemonId);
	if (i < 0) return [...hosts, h];
	const out = hosts.slice();
	out[i] = h;
	return out;
}

export function createHostsStore(deps: HostsStoreDeps) {
	let snap: HostsSnapshot = { hosts: [], loadError: null, known: false };
	const listeners = new Set<() => void>();
	let unlisten: (() => void)[] = [];
	// Bumped on every stop, so a listen promise that resolves late unlistens.
	let run = 0;

	const set = (next: HostsSnapshot): void => {
		snap = next;
		for (const cb of [...listeners]) cb();
	};

	const reload = async (): Promise<void> => {
		try {
			const hosts = await deps.list();
			set({ hosts, loadError: null, known: true });
		} catch (e) {
			set({ ...snap, loadError: hostErrorText(e) });
		}
	};

	const start = (): void => {
		const mine = ++run;
		const keep = (p: Promise<() => void>): void => {
			p.then((un) => {
				if (run === mine) unlisten.push(un);
				else un();
			}).catch((e) => console.error("[skein] hosts listener failed", e));
		};
		keep(deps.listenChanged(() => void reload()));
		keep(
			deps.listenState((p) => {
				const hosts = applyDaemonState(snap.hosts, p);
				if (hosts !== snap.hosts) set({ ...snap, hosts });
			}),
		);
		void reload();
	};

	const stop = (): void => {
		run++;
		for (const un of unlisten) un();
		unlisten = [];
	};

	return {
		getSnapshot: (): HostsSnapshot => snap,
		subscribe(cb: () => void): () => void {
			listeners.add(cb);
			if (listeners.size === 1) start();
			return () => {
				listeners.delete(cb);
				if (listeners.size === 0) stop();
			};
		},
		reload,
		/** A command's own answer, applied without waiting for the event. */
		upsert(h: HostView): void {
			set({ ...snap, hosts: upsertHost(snap.hosts, h) });
		},
		remove(daemonId: string): void {
			set({ ...snap, hosts: snap.hosts.filter((h) => h.daemonId !== daemonId) });
		},
	};
}

export type HostsStore = ReturnType<typeof createHostsStore>;

// The one copy of the daemon links (#1110): this computer's `peers.list` and
// that of each connected host. Reloaded on `skein://peers-changed`, on a local
// reconnect and when a host connects; a host that is not connected is dropped.
// The listeners run while anything is subscribed. Plain store, no React.

import type { DaemonState } from "../daemonState.ts";
import { hostErrorText } from "./hostErrorText.ts";
import { isHostConnected } from "./hostsModel.ts";
import type { HostsSnapshot } from "./hostsStore.ts";
import { parsePeersChanged } from "./peersChanged.ts";
import type { PeerEntry, PeerList } from "./types.ts";

export interface PeerListState {
	peers: PeerEntry[];
	/** True once a list came back: before it, `peers` says nothing. */
	known: boolean;
	loading: boolean;
	/** The last load failed; `peers` is what came before. */
	error: string | null;
}

export interface PeerLinksSnapshot {
	/** This computer's daemon id, null until it is known. */
	localId: string | null;
	local: PeerListState;
	/** By host daemon id; only connected hosts. */
	hosts: Readonly<Record<string, PeerListState>>;
}

interface Source<T> {
	getSnapshot(): T;
	subscribe(cb: () => void): () => void;
}

export interface PeerLinksStoreDeps {
	/** No argument: the local daemon. */
	list(daemon?: string): Promise<PeerList>;
	listenChanged(cb: (payload: unknown) => void): Promise<() => void>;
	hosts: Source<HostsSnapshot>;
	local: Source<{ state: DaemonState | null }>;
	localId(): string | null;
}

/** The slot key of the local daemon; a host id is never empty. */
const LOCAL = "";

const EMPTY: PeerListState = { peers: [], known: false, loading: false, error: null };

export function createPeerLinksStore(deps: PeerLinksStoreDeps) {
	let snap: PeerLinksSnapshot = { localId: null, local: EMPTY, hosts: {} };
	const listeners = new Set<() => void>();
	let unlisten: (() => void)[] = [];
	let run = 0;
	// One slot per daemon being loaded. Its identity is the sequence: an answer
	// for a slot that was replaced or removed is dropped.
	const slots = new Map<string, { busy: boolean; queued: boolean }>();
	/** The connection generation each connected host was loaded for. */
	const generations = new Map<string, number>();
	let localGeneration: number | null = null;

	const set = (next: PeerLinksSnapshot): void => {
		snap = next;
		for (const cb of [...listeners]) cb();
	};

	const read = (key: string): PeerListState =>
		key === LOCAL ? snap.local : (snap.hosts[key] ?? EMPTY);

	const write = (key: string, patch: Partial<PeerListState>): void => {
		const next = { ...read(key), ...patch };
		const localId = deps.localId();
		set(
			key === LOCAL
				? { ...snap, localId, local: next }
				: { ...snap, localId, hosts: { ...snap.hosts, [key]: next } },
		);
	};

	const load = (key: string): void => {
		const slot = slots.get(key) ?? { busy: false, queued: false };
		slots.set(key, slot);
		if (slot.busy) {
			slot.queued = true;
			return;
		}
		slot.busy = true;
		write(key, { loading: true });
		const done = (patch: Partial<PeerListState>): void => {
			if (slots.get(key) !== slot) return;
			slot.busy = false;
			write(key, { ...patch, loading: false });
			if (slot.queued) {
				slot.queued = false;
				load(key);
			}
		};
		(key === LOCAL ? deps.list() : deps.list(key)).then(
			(r) => done({ peers: r.peers, known: true, error: null }),
			(e) => done({ error: hostErrorText(e) }),
		);
	};

	/** A new connection: whatever is in flight belongs to the old one. */
	const loadFresh = (key: string): void => {
		slots.delete(key);
		load(key);
	};

	const drop = (daemonId: string): void => {
		slots.delete(daemonId);
		generations.delete(daemonId);
		if (!(daemonId in snap.hosts)) return;
		const { [daemonId]: _gone, ...hosts } = snap.hosts;
		set({ ...snap, hosts });
	};

	const syncHosts = (): void => {
		const connected = new Map<string, number>();
		for (const h of deps.hosts.getSnapshot().hosts) {
			if (isHostConnected(h) && h.state?.state === "connected") {
				connected.set(h.daemonId, h.state.generation);
			}
		}
		for (const id of [...generations.keys()]) if (!connected.has(id)) drop(id);
		for (const [id, generation] of connected) {
			if (generations.get(id) === generation) continue;
			generations.set(id, generation);
			loadFresh(id);
		}
	};

	const connectedLocalGeneration = (): number | null => {
		const s = deps.local.getSnapshot().state;
		return s?.state === "connected" ? s.generation : null;
	};

	const syncLocal = (): void => {
		const localId = deps.localId();
		if (localId !== snap.localId) set({ ...snap, localId });
		const generation = connectedLocalGeneration();
		if (generation === null || generation === localGeneration) return;
		localGeneration = generation;
		loadFresh(LOCAL);
	};

	const onChanged = (payload: unknown): void => {
		const p = parsePeersChanged(payload);
		if (p === null) return;
		const localId = deps.localId();
		if (p.daemon === localId) load(LOCAL);
		else if (generations.has(p.daemon)) load(p.daemon);
		// Which daemon is ours is not known yet: a spare reload is harmless.
		else if (localId === null) load(LOCAL);
	};

	const start = (): void => {
		const mine = ++run;
		generations.clear();
		set({ localId: deps.localId(), local: snap.local, hosts: {} });
		deps
			.listenChanged((payload) => {
				if (run === mine) onChanged(payload);
			})
			.then((un) => {
				if (run === mine) unlisten.push(un);
				else un();
			})
			.catch((e) => console.error("[skein] peers listener failed", e));
		unlisten.push(deps.hosts.subscribe(syncHosts), deps.local.subscribe(syncLocal));
		localGeneration = connectedLocalGeneration();
		load(LOCAL);
		syncHosts();
	};

	const stop = (): void => {
		run++;
		slots.clear();
		for (const un of unlisten) un();
		unlisten = [];
	};

	return {
		getSnapshot: (): PeerLinksSnapshot => snap,
		subscribe(cb: () => void): () => void {
			listeners.add(cb);
			if (listeners.size === 1) start();
			return () => {
				listeners.delete(cb);
				if (listeners.size === 0) stop();
			};
		},
		/** After a command. No argument: the local daemon. A host that is not
		 *  connected is not asked. */
		reload(daemon?: string): void {
			if (daemon === undefined) load(LOCAL);
			else if (generations.has(daemon)) load(daemon);
		},
	};
}

export type PeerLinksStore = ReturnType<typeof createPeerLinksStore>;

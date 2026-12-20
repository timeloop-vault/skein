// Carries out the decisions of hostRooms.ts against the rooms projection
// (#989). No React and no Tauri: the load, the storage, the projection, the
// timer and the state setter are injected. A remote host's failure never
// reaches the local load's retry card or the #167 refusal: nothing here
// touches that state.

import type { DaemonId } from "../daemonKeys.ts";
import type { RoomsProjection, RoomsUpdater } from "../roomsProjection.ts";
import type { DbLoadOutcome } from "../roomsStoreProbe.ts";
import type { Room } from "../types.ts";
import type { HostRoomsAction } from "./hostRooms.ts";
import {
	cacheEntries,
	loadRoomList,
	type RoomListStorage,
	removeRoomList,
	saveRoomList,
	stubRooms,
} from "./roomListCache.ts";

/** Wait before the n-th retry of a failed load (0-based): 1 s, 2 s, 5 s, then
 *  every 5 s. A retry is one load of one room list, so it is cheap. */
const RETRY_DELAYS_MS = [1000, 2000, 5000] as const;
export function retryDelayMs(attempt: number): number {
	return RETRY_DELAYS_MS[Math.min(attempt, RETRY_DELAYS_MS.length - 1)] ?? 5000;
}

export interface HostRoomsRunnerDeps {
	projection: Pick<RoomsProjection, "begin" | "finish" | "replace">;
	apply(update: RoomsUpdater): void;
	load(daemon: DaemonId): Promise<DbLoadOutcome>;
	storage: RoomListStorage;
	/** Whether the host is connected right now (the latest list, not the one
	 *  the action was decided from). */
	isLive(daemon: DaemonId): boolean;
	/** Runs `fn` after `ms`; returns the cancel. Injected so tests need no time. */
	schedule(fn: () => void, ms: number): () => void;
	/** Called when a daemon's loaded state (see `isLoaded`) changed. */
	onLoadedChange?(): void;
}

export function createHostRoomsRunner(d: HostRoomsRunnerDeps) {
	// Each action for a daemon supersedes the ones before it: a load that
	// finishes after a newer action is discarded, never installed.
	const epoch = new Map<DaemonId, number>();
	// Daemons whose rooms in state are live rooms of the current connection.
	// Only these are written to the cache; stubs never are.
	const live = new Set<DaemonId>();
	const lastSaved = new Map<DaemonId, string>();
	// A pending retry per daemon and how many have failed in a row.
	const retryCancel = new Map<DaemonId, () => void>();
	const failures = new Map<DaemonId, number>();

	const markLive = (daemon: DaemonId, isLive: boolean): void => {
		if (live.has(daemon) === isLive) return;
		if (isLive) live.add(daemon);
		else live.delete(daemon);
		d.onLoadedChange?.();
	};

	const cancelRetry = (daemon: DaemonId): void => {
		retryCancel.get(daemon)?.();
		retryCancel.delete(daemon);
	};

	const showStubs = (daemon: DaemonId): void => {
		markLive(daemon, false);
		d.apply(d.projection.replace(daemon, stubRooms(daemon, loadRoomList(d.storage, daemon))));
	};

	// A load that failed while the host stays connected is tried again: the
	// host would otherwise show as connecting until the next new connection.
	const failed = (daemon: DaemonId, mine: number): void => {
		showStubs(daemon);
		if (!d.isLive(daemon)) return;
		const attempt = failures.get(daemon) ?? 0;
		failures.set(daemon, attempt + 1);
		cancelRetry(daemon);
		retryCancel.set(
			daemon,
			d.schedule(() => {
				retryCancel.delete(daemon);
				// A newer action for this daemon, or the host going away, ends it.
				if (epoch.get(daemon) !== mine || !d.isLive(daemon)) return;
				startLoad(daemon, mine);
			}, retryDelayMs(attempt)),
		);
	};

	const startLoad = (daemon: DaemonId, mine: number): void => {
		d.projection.begin(daemon);
		d.load(daemon).then(
			(outcome) => {
				if (epoch.get(daemon) !== mine) return;
				try {
					if (!d.isLive(daemon)) {
						showStubs(daemon);
						return;
					}
					d.apply(d.projection.finish(daemon, outcome.rooms, outcome.seq));
					failures.delete(daemon);
					markLive(daemon, true);
				} catch (err) {
					console.warn(`[skein] rooms of host ${daemon} could not be installed:`, err);
					failed(daemon, mine);
				}
			},
			(err: unknown) => {
				if (epoch.get(daemon) !== mine) return;
				console.warn(`[skein] rooms of host ${daemon} could not be loaded:`, err);
				// Never leave the slot hydrating: it would queue events forever.
				failed(daemon, mine);
			},
		);
	};

	return {
		run(actions: readonly HostRoomsAction[]): void {
			for (const a of actions) {
				const mine = (epoch.get(a.daemon) ?? 0) + 1;
				epoch.set(a.daemon, mine);
				cancelRetry(a.daemon);
				failures.delete(a.daemon);
				switch (a.kind) {
					case "load":
						// A new connection while the previous one's rooms are shown: those
						// harnesses belong to a daemon process that may be gone, and commands
						// would go to the new one. Back to cached stubs (nothing mounted,
						// nothing able to send input) until the new load installs; the host
						// reads as connecting meanwhile.
						if (live.has(a.daemon)) showStubs(a.daemon);
						startLoad(a.daemon, mine);
						break;
					case "stub":
						showStubs(a.daemon);
						break;
					case "drop":
					case "forget":
						markLive(a.daemon, false);
						d.apply(d.projection.replace(a.daemon, []));
						if (a.kind === "forget") {
							removeRoomList(d.storage, a.daemon);
							lastSaved.delete(a.daemon);
						}
						break;
				}
			}
		},
		/** Whether the host's rooms in state are live rooms of its current
		 *  connection (false while its first load is pending or failing). */
		isLoaded(daemon: DaemonId): boolean {
			return live.has(daemon);
		},
		/** Call on every change of the rooms state: saves the room list of each
		 *  host whose live rooms changed. */
		onRooms(rooms: readonly Room[]): void {
			for (const daemon of live) {
				if (!d.isLive(daemon)) continue;
				const mine = rooms.filter((r) => r.daemon === daemon);
				const json = JSON.stringify(cacheEntries(mine));
				if (lastSaved.get(daemon) === json) continue;
				lastSaved.set(daemon, json);
				saveRoomList(d.storage, daemon, mine);
			}
		},
		/** Cancels every retry and discards loads still in flight. The runner
		 *  stays usable: the next `run` starts afresh. */
		dispose(): void {
			for (const daemon of [...retryCancel.keys()]) cancelRetry(daemon);
			for (const [daemon, n] of epoch) epoch.set(daemon, n + 1);
		},
	};
}

export type HostRoomsRunner = ReturnType<typeof createHostRoomsRunner>;

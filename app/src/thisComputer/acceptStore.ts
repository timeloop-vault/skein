// The last `accept.status` of this computer's daemon (#1210), or null before
// the first read. Re-read on `skein://accept-changed` and on every (re)connect
// of the local daemon. The daemon announces no device connect or disconnect,
// so the status is also polled while accepting is not off. Runs while anything
// is subscribed. Plain store, no React, dependencies injected.

import type { DaemonStateSnapshot } from "../daemonState.ts";
import type { AcceptChange, AcceptStatus } from "./types.ts";

export const ACCEPT_POLL_MS = 5_000;

export interface AcceptStoreDeps {
	read(): Promise<AcceptStatus>;
	write(change: AcceptChange): Promise<AcceptStatus>;
	listenChanged(cb: () => void): Promise<() => void>;
	/** Calls `cb` each time the local daemon connects anew. */
	listenConnected(cb: () => void): () => void;
	/** Repeats `cb` every `ms`; returns the cancel function. */
	every(ms: number, cb: () => void): () => void;
}

/** Calls `cb` when the local daemon reaches a connection it was not on. */
export function onDaemonConnected(
	store: { getSnapshot(): DaemonStateSnapshot; subscribe(cb: () => void): () => void },
	cb: () => void,
): () => void {
	const generation = (): number | null => {
		const { state } = store.getSnapshot();
		return state?.state === "connected" ? state.generation : null;
	};
	let last = generation();
	return store.subscribe(() => {
		const next = generation();
		const anew = next !== null && next !== last;
		last = next;
		if (anew) cb();
	});
}

export function createAcceptStore(deps: AcceptStoreDeps) {
	let status: AcceptStatus | null = null;
	const listeners = new Set<() => void>();
	let unlisten: (() => void)[] = [];
	let stopPoll: (() => void) | null = null;
	// Bumped on every stop, so a listen promise that resolves late unlistens.
	let run = 0;
	// Reads are numbered, so an older answer never replaces a newer one.
	let asked = 0;
	let applied = 0;

	const syncPoll = (): void => {
		const wanted = listeners.size > 0 && status !== null && status.state !== "off";
		if (wanted && !stopPoll) {
			stopPoll = deps.every(ACCEPT_POLL_MS, () => void reload());
		} else if (!wanted && stopPoll) {
			stopPoll();
			stopPoll = null;
		}
	};

	const apply = (seq: number, next: AcceptStatus): void => {
		if (seq <= applied) return;
		applied = seq;
		if (JSON.stringify(next) === JSON.stringify(status)) return;
		status = next;
		syncPoll();
		for (const cb of [...listeners]) cb();
	};

	/** False when this read failed and the status may be old. */
	const reload = async (): Promise<boolean> => {
		const seq = ++asked;
		try {
			apply(seq, await deps.read());
			return true;
		} catch (e) {
			console.warn("[skein] accept status read failed:", e);
			return false;
		}
	};

	const start = (): void => {
		const mine = ++run;
		// The first read follows the registration, so no change falls between.
		deps
			.listenChanged(() => void reload())
			.then((un) => {
				if (run !== mine) return un();
				unlisten.push(un);
				void reload();
			})
			.catch((e) => {
				console.error("[skein] accept listener failed", e);
				void reload();
			});
		unlisten.push(deps.listenConnected(() => void reload()));
		syncPoll();
	};

	const stop = (): void => {
		run++;
		for (const un of unlisten) un();
		unlisten = [];
		syncPoll();
	};

	return {
		getSnapshot: (): AcceptStatus | null => status,
		subscribe(cb: () => void): () => void {
			listeners.add(cb);
			if (listeners.size === 1) start();
			return () => {
				listeners.delete(cb);
				if (listeners.size === 0) stop();
			};
		},
		reload,
		/** Changes the setting and applies the answer; rejects with its code. */
		async change(c: AcceptChange): Promise<AcceptStatus> {
			const next = await deps.write(c);
			// Numbered on arrival: reads still under way are older than this.
			apply(++asked, next);
			return next;
		},
	};
}

export type AcceptStore = ReturnType<typeof createAcceptStore>;

// Diff-based sync of the rooms state with the daemon's room store (#729).
// Replaces the coalesced wholesale save (#594): the daemon now decides what is
// written promptly and what is debounced, so the client sends every change.
//
// Pure: no React, no Tauri. Calls and timers are injected.

import { dropClosingMutations, isClosing, pruneClosing } from "./closingHarnesses";
import { applyRoomChanges } from "./roomChanges";
import {
	diffRooms,
	type RoomChange,
	type RoomMutation,
	type RoomsApplyOutcome,
	type RoomsChanged,
} from "./roomMutations";
import { rebaseRemote } from "./roomsRebase";
import type { Room } from "./types";

export const SYNC_RETRY_MS = 2000;

export interface RoomsSync {
	/** The rooms the daemon is known to hold (after a successful load). */
	setBaseline(rooms: Room[]): void;
	/** Report the latest local rooms; sends the diff unless one call is in flight. */
	update(rooms: Room[]): void;
	/**
	 * Start buffering foreign events (call before the load). Clears the queue
	 * and any baseline, so calling it again is the retry of a failed load.
	 */
	beginHydrate(): void;
	/**
	 * `rows` as the daemon returned them, `local` what the hydrate installs.
	 * Sets the baseline to rows + queued changes, ends buffering and returns
	 * `local` with the queued changes merged in (same reference when none).
	 * `seq` is the load's event seq: queued events stamped at or below it are
	 * already in `rows` and are dropped, and later ones at or below it too.
	 */
	finishHydrate(rows: readonly Room[], local: readonly Room[], seq?: number): Room[];
	/**
	 * A daemon change event. Null for our own echo, no changes or no baseline.
	 * Otherwise moves the baseline once, now, and returns a PURE rebase to use
	 * as a setState updater (same reference back when nothing changes).
	 */
	remote(payload: RoomsChanged): ((local: readonly Room[]) => Room[]) | null;
	/** Wait for the in-flight call and send the latest diff, without asking the
	 *  daemon to flush to disk (#731: the record must be there, not on disk). */
	drain(): Promise<void>;
	/** Drain the chain, send the latest diff, then flush the daemon. Never rejects. */
	flush(): Promise<void>;
	dispose(): void;
}

export interface RoomsSyncOptions {
	clientId: string;
	apply: (mutations: RoomMutation[]) => Promise<RoomsApplyOutcome>;
	flushDaemon: () => Promise<unknown>;
	/** False sends nothing (not loaded / load failed). */
	canSync?: () => boolean;
	onError?: (what: string, err: unknown) => void;
	retryMs?: number;
	setTimer?: (fn: () => void, ms: number) => unknown;
	clearTimer?: (handle: unknown) => void;
}

/** `snap`, but each closing harness as `old` had it (or absent when `old` did
 *  not have it). Same reference when nothing is closing. */
function withoutClosing(snap: Room[], old: Room[]): Room[] {
	if (!snap.some((r) => r.harnesses.some((h) => isClosing(h.id)))) return snap;
	return snap.map((r) => {
		if (!r.harnesses.some((h) => isClosing(h.id))) return r;
		const before = old.find((o) => o.id === r.id)?.harnesses ?? [];
		const harnesses = r.harnesses.flatMap((h) => {
			if (!isClosing(h.id)) return [h];
			const prev = before.find((b) => b.id === h.id);
			return prev ? [prev] : [];
		});
		return { ...r, harnesses };
	});
}

export function createRoomsSync(opts: RoomsSyncOptions): RoomsSync {
	const retryMs = opts.retryMs ?? SYNC_RETRY_MS;
	const setTimer = opts.setTimer ?? ((fn, ms) => setTimeout(fn, ms));
	const clearTimer = opts.clearTimer ?? ((h) => clearTimeout(h as ReturnType<typeof setTimeout>));
	const onError =
		opts.onError ??
		((what, err) => {
			console.error(`[skein] ${what} failed:`, err instanceof Error ? err.message : String(err));
		});

	let baseline: Room[] | null = null;
	let latest: Room[] | null = null;
	let running = false;
	let chain: Promise<void> = Promise.resolve();
	let retryTimer: unknown = null;
	let disposed = false;
	// Remote changes received while a call is in flight; re-applied on top of
	// the snapshot that call sent.
	let flightRemote: RoomChange[] = [];
	// Foreign changes received between beginHydrate and finishHydrate.
	let hydrating = false;
	let queued: { seq: number; changes: RoomChange[] }[] = [];
	// The load's event seq: a stamped event at or below it is already in the rows.
	// Only beginHydrate resets it. The seq restarts with the daemon, so a client
	// that outlives its daemon (#796) must re-hydrate on a new instance id.
	let watermark = 0;
	const covered = (seq: number | undefined): boolean =>
		seq !== undefined && seq > 0 && seq <= watermark;

	const cancelRetry = () => {
		if (retryTimer !== null) clearTimer(retryTimer);
		retryTimer = null;
	};

	const run = async (): Promise<void> => {
		try {
			for (;;) {
				if (disposed || baseline === null || latest === null) return;
				if (opts.canSync && !opts.canSync()) return;
				const snap = latest;
				// A closed harness has left state: its guard entry is done.
				pruneClosing(new Set(snap.flatMap((r) => r.harnesses.map((h) => h.id))));
				// The one point where a diff becomes the mutations we send: a harness
				// the client asked the daemon to close must not be written back.
				const mutations = dropClosingMutations(diffRooms(baseline, snap));
				if (mutations.length === 0) return;
				flightRemote = [];
				let outcome: RoomsApplyOutcome;
				try {
					outcome = await opts.apply(mutations);
				} catch (err) {
					onError("rooms_apply", err);
					// A newer snapshot may have arrived mid-flight; its update() was
					// swallowed by this call, so the retry is what sends it.
					if (!disposed) {
						retryTimer = setTimer(() => {
							retryTimer = null;
							void pump();
						}, retryMs);
					}
					return;
				}
				for (const s of outcome.skipped ?? []) {
					console.warn(
						`[skein] rooms_apply skipped mutation ${s.index} (${mutations[s.index]?.type ?? "?"}): ${s.reason}`,
					);
				}
				// A dropped closing-harness edit was not sent, so the baseline keeps
				// the old version of it: if the close fails, the edit still syncs.
				baseline = applyRoomChanges(withoutClosing(snap, baseline), flightRemote);
			}
		} finally {
			running = false;
		}
	};

	const pump = (): Promise<void> => {
		if (running) return chain;
		cancelRetry();
		running = true;
		chain = run();
		return chain;
	};

	return {
		setBaseline(rooms) {
			baseline = rooms;
		},
		beginHydrate() {
			hydrating = true;
			queued = [];
			watermark = 0;
			baseline = null;
		},
		finishHydrate(rows, local, seq) {
			watermark = seq ?? 0;
			const changes = queued.filter((q) => !covered(q.seq)).flatMap((q) => q.changes);
			queued = [];
			hydrating = false;
			baseline = applyRoomChanges(rows, changes);
			return rebaseRemote(rows, local, changes).local;
		},
		update(rooms) {
			if (disposed) return;
			latest = rooms;
			void pump();
		},
		remote(payload) {
			if (payload.origin === opts.clientId || payload.changes.length === 0) return null;
			if (hydrating) {
				queued.push({ seq: payload.seq ?? 0, changes: payload.changes });
				return null;
			}
			if (baseline === null || covered(payload.seq)) return null;
			const oldBaseline = baseline;
			const changes = payload.changes;
			baseline = applyRoomChanges(oldBaseline, changes);
			if (running) flightRemote.push(...changes);
			return (local) => rebaseRemote(oldBaseline, local, changes).local;
		},
		async drain() {
			// One tick first: a child effect (a terminal mount) asks before the
			// parent effect that reports the new rooms (`update`) has run.
			await Promise.resolve();
			while (running) await chain;
			await pump();
		},
		async flush() {
			while (running) await chain;
			await pump();
			try {
				await opts.flushDaemon();
			} catch (err) {
				onError("rooms_flush", err);
			}
		},
		dispose() {
			disposed = true;
			cancelRetry();
		},
	};
}

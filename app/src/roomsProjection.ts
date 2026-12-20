// The rooms projection (#758 batch 5): the webview's rooms state is the
// daemon's snapshot (`db_load_rooms`) plus the `skein://rooms-changed` stream,
// nothing else. No baseline, no diff, no rebase, no sending: every write is a
// room command and its result arrives here as an event.
//
// Since #986 it is a projection per daemon: each daemon has its own hydrating
// flag, queue and seq watermark (a seq is per daemon), and an event changes
// only the rooms of the daemon that sent it.
//
// Pure: no React, no Tauri.

import { asDaemonId, type DaemonId } from "./daemonKeys.ts";
import { applyRoomChanges } from "./roomChanges.ts";
import { toClientRoom } from "./roomKeys.ts";
import type { RoomChange, RoomsChanged } from "./roomsWire.ts";
import type { Room, WireRoom } from "./types.ts";

export type RoomsUpdater = (prev: readonly Room[]) => Room[];

export interface RoomsProjection {
	/**
	 * Start buffering `daemon`'s events (call before its load). Resets that
	 * daemon only: clears its queue and watermark, so calling it again is the
	 * retry of a failed load. Other daemons' slots are untouched.
	 */
	begin(daemon: DaemonId): void;
	/**
	 * `rows` as `daemon` returned them, `seq` the load's event seq. Ends that
	 * daemon's buffering and returns a pure updater that replaces the daemon's
	 * rooms in `prev` (others untouched) with `rows` plus the buffered events
	 * applied in order; events stamped at or below `seq` are already in `rows`
	 * and are dropped.
	 */
	finish(daemon: DaemonId, rows: readonly WireRoom[], seq?: number): RoomsUpdater;
	/**
	 * A daemon change event. Null when it is buffered (that daemon is loading),
	 * carries no changes, no daemon, or is covered by the load's snapshot.
	 * Otherwise a PURE updater for setState (same reference back when nothing
	 * changes).
	 */
	apply(payload: RoomsChanged): RoomsUpdater | null;
	/**
	 * Replaces `daemon`'s rooms with `rooms` as they are (stubs, or none) and
	 * closes its slot: its events are dropped until the next `begin`. Used while
	 * a host is not connected (#989); other daemons' rooms are untouched.
	 */
	replace(daemon: DaemonId, rooms: readonly Room[]): RoomsUpdater;
	/**
	 * Sets the order of the remote hosts. Every updater this projection returns
	 * keeps the local daemon's rooms (any daemon not listed) first, then each
	 * host's in this order, each daemon keeping its own order. The returned
	 * updater applies the new order to rooms already in state.
	 */
	setHostOrder(hosts: readonly DaemonId[]): RoomsUpdater;
}

interface DaemonSlot {
	hydrating: boolean;
	queued: { seq: number; changes: RoomChange[] }[];
	// The load's event seq: a stamped event at or below it is already in the rows.
	// Only begin resets it. The seq restarts with the daemon, so a client that
	// outlives its daemon (#796) must re-hydrate on a new instance id.
	watermark: number;
}

/** `mine` takes the places `daemon`'s rooms held in `prev`; extra ones go last. */
function splice(prev: readonly Room[], daemon: DaemonId, mine: readonly Room[]): Room[] {
	let next = 0;
	const out: Room[] = [];
	for (const r of prev) {
		if (r.daemon !== daemon) out.push(r);
		else if (next < mine.length) out.push(mine[next++] as Room);
	}
	while (next < mine.length) out.push(mine[next++] as Room);
	return out;
}

export function createRoomsProjection(): RoomsProjection {
	// Rank by daemon: anything that is not a listed host (the local daemon) is
	// 0, hosts follow in list order. A stable sort then keeps each daemon's own
	// order, which `roomPut` appends to and `roomsOrder` rearranges.
	let hostRank = new Map<DaemonId, number>();
	const rankOf = (r: Room): number => hostRank.get(r.daemon) ?? 0;
	const ordered = (rooms: readonly Room[]): readonly Room[] => {
		let sorted = true;
		for (let i = 1; i < rooms.length && sorted; i++) {
			sorted = rankOf(rooms[i - 1] as Room) <= rankOf(rooms[i] as Room);
		}
		return sorted ? rooms : [...rooms].sort((a, b) => rankOf(a) - rankOf(b));
	};
	// A slot exists from `begin` or `finish`. Events are queued only while a
	// load is in flight (between begin and finish). An event from a daemon with
	// no slot is dropped: any load for it is requested after its own `begin`,
	// so the snapshot is taken after the event and covers it. Nothing is held
	// for a daemon that never loads, so no buffer is unbounded.
	const slots = new Map<DaemonId, DaemonSlot>();
	const covered = (s: DaemonSlot, seq: number | undefined): boolean =>
		seq !== undefined && seq > 0 && seq <= s.watermark;
	let warned = false;

	return {
		begin(daemon) {
			slots.set(daemon, { hydrating: true, queued: [], watermark: 0 });
		},
		finish(daemon, rows, seq) {
			let s = slots.get(daemon);
			if (s === undefined) {
				s = { hydrating: false, queued: [], watermark: 0 };
				slots.set(daemon, s);
			}
			s.watermark = seq ?? 0;
			const changes = s.queued.filter((q) => !covered(s, q.seq)).flatMap((q) => q.changes);
			s.queued = [];
			s.hydrating = false;
			const fresh = rows.map((r) => toClientRoom(daemon, r));
			// Replace the daemon's rooms; keep the slots of the other daemons'.
			return (prev) => [...ordered(splice(prev, daemon, applyRoomChanges(fresh, daemon, changes)))];
		},
		replace(daemon, rooms) {
			// No slot = events dropped (see the note above `slots`).
			slots.delete(daemon);
			return (prev) => [...ordered(splice(prev, daemon, rooms))];
		},
		setHostOrder(hosts) {
			hostRank = new Map(hosts.map((d, i) => [d, i + 1]));
			return (prev) => [...ordered(prev)];
		},
		apply(payload) {
			if (payload.changes.length === 0) return null;
			if (payload.daemon === undefined || payload.daemon === "") {
				if (!warned) {
					warned = true;
					console.warn("[skein] rooms-changed without a daemon id dropped");
				}
				return null;
			}
			let daemon: DaemonId;
			try {
				daemon = asDaemonId(payload.daemon);
			} catch {
				console.warn("[skein] rooms-changed with an invalid daemon id dropped");
				return null;
			}
			const s = slots.get(daemon);
			if (s === undefined) return null;
			if (s.hydrating) {
				s.queued.push({ seq: payload.seq ?? 0, changes: payload.changes });
				return null;
			}
			if (covered(s, payload.seq)) return null;
			const changes = payload.changes;
			return (prev) => {
				const next = applyRoomChanges(prev, daemon, changes);
				// A new room is appended; it must not land after another daemon's.
				return next === prev ? next : [...ordered(next)];
			};
		},
	};
}

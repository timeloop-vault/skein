// The rooms projection (#758 batch 5): the webview's rooms state is the
// daemon's snapshot (`db_load_rooms`) plus the `skein://rooms-changed` stream,
// nothing else. No baseline, no diff, no rebase, no sending: every write is a
// room command and its result arrives here as an event.
//
// Pure: no React, no Tauri.

import { applyRoomChanges } from "./roomChanges";
import type { RoomChange, RoomsChanged } from "./roomsWire";
import type { Room } from "./types";

export interface RoomsProjection {
	/**
	 * Start buffering events (call before the load). Clears the queue and the
	 * watermark, so calling it again is the retry of a failed load.
	 */
	begin(): void;
	/**
	 * `rows` as the daemon returned them, `seq` the load's event seq. Ends
	 * buffering and returns `rows` with the buffered events applied in order;
	 * events stamped at or below `seq` are already in `rows` and are dropped.
	 */
	finish(rows: readonly Room[], seq?: number): Room[];
	/**
	 * A daemon change event. Null when it is buffered (hydrating), carries no
	 * changes, or is covered by the load's snapshot. Otherwise a PURE updater
	 * for setState (same reference back when nothing changes).
	 */
	apply(payload: RoomsChanged): ((prev: readonly Room[]) => Room[]) | null;
}

export function createRoomsProjection(): RoomsProjection {
	// Buffering until the first finish: an event before the first load is
	// either covered by it or buffered into it.
	let hydrating = true;
	let queued: { seq: number; changes: RoomChange[] }[] = [];
	// The load's event seq: a stamped event at or below it is already in the rows.
	// Only begin resets it. The seq restarts with the daemon, so a client that
	// outlives its daemon (#796) must re-hydrate on a new instance id.
	let watermark = 0;
	const covered = (seq: number | undefined): boolean =>
		seq !== undefined && seq > 0 && seq <= watermark;

	return {
		begin() {
			hydrating = true;
			queued = [];
			watermark = 0;
		},
		finish(rows, seq) {
			watermark = seq ?? 0;
			const changes = queued.filter((q) => !covered(q.seq)).flatMap((q) => q.changes);
			queued = [];
			hydrating = false;
			return applyRoomChanges(rows, changes);
		},
		apply(payload) {
			if (payload.changes.length === 0) return null;
			if (hydrating) {
				queued.push({ seq: payload.seq ?? 0, changes: payload.changes });
				return null;
			}
			if (covered(payload.seq)) return null;
			const changes = payload.changes;
			return (prev) => applyRoomChanges(prev, changes);
		},
	};
}

// #758 batch 4: the view's own marks (a harness's `pendingNotifications`
// badge, a room's `attention`) are written by the daemon, not by the webview.
// These send the patch the pure decisions (harnessNotifyLogic.pendingPatch,
// roomAttention.attentionClearPatch) produced. No optimistic echo: the rooms
// state follows `skein://rooms-changed`. A refusal is logged, except that a
// harness or room that is already gone needs no mark and is a quiet no-op.

import type { MutableRefObject } from "react";
import { type PendingPatch, pendingPatch } from "./harnessNotifyLogic.ts";
import { REQUESTED_EXPIRY_MS } from "./requestedActiveHarness.ts";
import { type AttentionPatch, attentionClearPatch } from "./roomAttention.ts";
import { type PatchDeps, patchHarness, patchRoom } from "./roomPatch.ts";
import type { Room } from "./types.ts";

type Deps = Partial<PatchDeps>;

function swallow(what: string, err: unknown): void {
	const msg = err instanceof Error ? err.message : String(err);
	if (/unknown_harness|unknown_room/.test(msg)) {
		console.debug(`[skein] ${what} skipped (gone):`, msg);
		return;
	}
	console.warn(`[skein] ${what} failed:`, msg);
}

function localRevisionOf(roomsRef: MutableRefObject<Room[]>) {
	return (id: string) => roomsRef.current.find((r) => r.id === id)?.revision;
}

export function sendPendingPatch(
	roomsRef: MutableRefObject<Room[]>,
	patch: PendingPatch | null,
	deps: Deps = {},
): Promise<void> {
	if (!patch) return Promise.resolve();
	return patchHarness(patch.roomId, patch.harnessId, patch.fields, {
		localRevision: localRevisionOf(roomsRef),
		...deps,
	}).catch((err: unknown) => swallow("pendingNotifications patch", err));
}

export function sendAttentionPatch(
	roomsRef: MutableRefObject<Room[]>,
	patch: AttentionPatch | null,
	deps: Deps = {},
): Promise<void> {
	if (!patch) return Promise.resolve();
	return patchRoom(patch.roomId, patch.fields, {
		localRevision: localRevisionOf(roomsRef),
		...deps,
	}).catch((err: unknown) => swallow("attention patch", err));
}

// Badge SETs in flight, by harness id. The state shows a set only on the
// event, so decisions read this beside it. An entry is live from the send until
// the state shows the badge (>= 1), the patch fails, or LIVE_MS have passed
// (checked lazily on read, so a patch that never settles cannot block forever).
interface SetEntry {
	promise: Promise<void>;
	startedAt: number;
}
const setsInFlight = new Map<string, SetEntry>();

type WriteDeps = Deps & { now?: () => number };

function stateBadge(roomsRef: MutableRefObject<Room[]>, harnessId: string): number {
	for (const r of roomsRef.current) {
		const h = r.harnesses.find((x) => x.id === harnessId);
		if (h) return h.pendingNotifications ?? 0;
	}
	return 0;
}

function liveEntry(
	roomsRef: MutableRefObject<Room[]>,
	harnessId: string,
	now: number,
): SetEntry | null {
	const e = setsInFlight.get(harnessId);
	if (!e) return null;
	if (now - e.startedAt >= REQUESTED_EXPIRY_MS || stateBadge(roomsRef, harnessId) >= 1) {
		setsInFlight.delete(harnessId);
		return null;
	}
	return e;
}

/** True while a badge set for `harnessId` is live (see above). */
export function pendingSetInFlight(
	roomsRef: MutableRefObject<Room[]>,
	harnessId: string,
	now: number = Date.now(),
): boolean {
	return liveEntry(roomsRef, harnessId, now) !== null;
}

/** Set (1) or clear (0) a harness's badge, deciding from the current state.
 *  A set is skipped while one is live for the harness. A clear asked while a
 *  set is live waits for it (at most the entry's remaining life), then is sent
 *  even though the state may still read 0 (the event is not there yet), or the
 *  badge would stick. */
export function writePending(
	roomsRef: MutableRefObject<Room[]>,
	harnessId: string,
	target: 0 | 1,
	roomId?: string,
	writeDeps: WriteDeps = {},
): Promise<void> {
	const { now: nowFn = Date.now, ...deps } = writeDeps;
	const now = nowFn();
	const live = liveEntry(roomsRef, harnessId, now);
	if (target === 1) {
		if (live) return live.promise;
		const patch = pendingPatch(roomsRef.current, harnessId, 1, roomId);
		if (!patch) return Promise.resolve();
		const entry: SetEntry = { promise: Promise.resolve(), startedAt: now };
		entry.promise = patchHarness(patch.roomId, patch.harnessId, patch.fields, {
			localRevision: localRevisionOf(roomsRef),
			...deps,
		}).catch((err: unknown) => {
			// A failed or refused set ends the entry at once.
			if (setsInFlight.get(harnessId) === entry) setsInFlight.delete(harnessId);
			swallow("pendingNotifications patch", err);
		});
		setsInFlight.set(harnessId, entry);
		return entry.promise;
	}
	if (live) {
		const remaining = Math.max(0, REQUESTED_EXPIRY_MS - (now - live.startedAt));
		let timer: ReturnType<typeof setTimeout> | undefined;
		const timeout = new Promise<void>((resolve) => {
			timer = setTimeout(resolve, remaining);
		});
		return Promise.race([live.promise, timeout]).then(() => {
			clearTimeout(timer);
			if (setsInFlight.get(harnessId) === live) setsInFlight.delete(harnessId);
			return sendPendingPatch(
				roomsRef,
				pendingPatch(roomsRef.current, harnessId, 0, roomId, true),
				deps,
			);
		});
	}
	return sendPendingPatch(roomsRef, pendingPatch(roomsRef.current, harnessId, 0, roomId), deps);
}

/** Clear the active room's attention mark when it has one. */
export function writeAttentionClear(
	roomsRef: MutableRefObject<Room[]>,
	activeRoomId: string | null,
	deps: Deps = {},
): Promise<void> {
	return sendAttentionPatch(roomsRef, attentionClearPatch(roomsRef.current, activeRoomId), deps);
}

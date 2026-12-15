// #758 batch 4: the last active harness the webview ASKED for, per room.
// `Room.activeHarnessId` is daemon-owned and follows `rooms-changed`, so for a
// beat after a switch request the state still shows the old harness. Code that
// decides from "the active harness" (a repeated switch, Mod+Tab cycling, the
// on-view badge clear) reads this memory first. It is send-side intent only:
// never rendered, never merged into the rooms state.
//
// An entry ends when the room's state shows the requested id, when the command
// is refused or fails (`clear`), or after EXPIRY_MS (another client may have
// moved the active harness meanwhile). Expiry and the state check are lazy,
// on read, so nothing runs on a timer.

export const REQUESTED_EXPIRY_MS = 3000;

interface RoomLike {
	id: string;
	activeHarnessId: string;
}

interface Entry {
	harnessId: string;
	at: number;
}

export class RequestedActiveHarness {
	private readonly entries = new Map<string, Entry>();

	/** Remember that `harnessId` was just requested as `roomId`'s active harness. */
	note(roomId: string, harnessId: string, now: number): void {
		this.entries.set(roomId, { harnessId, at: now });
	}

	/** Forget the room's request. With `harnessId`, only when that is still the
	 *  one remembered (a refusal of an older request must not end a newer one). */
	clear(roomId: string, harnessId?: string): void {
		if (harnessId !== undefined && this.entries.get(roomId)?.harnessId !== harnessId) return;
		this.entries.delete(roomId);
	}

	/** The requested id while it is still pending for `room`, else null. */
	pending(room: RoomLike, now: number): string | null {
		const entry = this.entries.get(room.id);
		if (!entry) return null;
		if (room.activeHarnessId === entry.harnessId || now - entry.at >= REQUESTED_EXPIRY_MS) {
			this.entries.delete(room.id);
			return null;
		}
		return entry.harnessId;
	}

	/** Ms until the room's pending request expires, or null when none is pending. */
	expiresIn(room: RoomLike, now: number): number | null {
		if (this.pending(room, now) === null) return null;
		const entry = this.entries.get(room.id);
		return entry ? Math.max(0, REQUESTED_EXPIRY_MS - (now - entry.at)) : null;
	}

	/** What the user has made active: the pending request, else the state. */
	effectiveActive(room: RoomLike, now: number): string {
		return this.pending(room, now) ?? room.activeHarnessId;
	}
}

/** The harness `delta` steps from the effective active one (wraps; an unknown
 *  active id counts as the first). Null for a room with no harnesses. */
export function cycleTarget(
	memory: RequestedActiveHarness,
	room: RoomLike & { harnesses: readonly { id: string }[] },
	delta: number,
	now: number,
): string | null {
	const n = room.harnesses.length;
	if (n === 0) return null;
	const from = memory.effectiveActive(room, now);
	const idx = Math.max(
		0,
		room.harnesses.findIndex((h) => h.id === from),
	);
	return room.harnesses[(idx + delta + n) % n]?.id ?? null;
}

/** The webview's one memory. */
export const requestedActive = new RequestedActiveHarness();

/** Should the on-view effect clear `displayedHarnessId`'s badge now? Not while
 *  a different harness is pending as requested for that room: the user is about
 *  to land there and has not seen the displayed one. */
export function shouldClearDisplayedBadge(
	pendingRequested: string | null,
	displayedHarnessId: string,
): boolean {
	return pendingRequested === null || pendingRequested === displayedHarnessId;
}

/** When the clear was skipped because another harness is pending as requested,
 *  the ms after which to re-check (the entry may simply expire: another client
 *  moved the active harness, or the event was lost). Null when not skipped. */
export function recheckDelay(
	pendingRequested: string | null,
	displayedHarnessId: string,
	expiresInMs: number | null,
): number | null {
	if (shouldClearDisplayedBadge(pendingRequested, displayedHarnessId)) return null;
	return expiresInMs;
}

/** At the re-check: clear the then-displayed harness only when its room is still
 *  the active one and no other harness is pending as requested any more. */
export function shouldClearOnRecheck(
	roomStillActive: boolean,
	pendingRequested: string | null,
	displayedHarnessId: string,
): boolean {
	return roomStillActive && shouldClearDisplayedBadge(pendingRequested, displayedHarnessId);
}

/** Schedules the one re-check described above; returns a canceller. `recheck`
 *  runs the clear decision afresh against the current state. */
export function scheduleRecheck(delayMs: number | null, recheck: () => void): () => void {
	if (delayMs === null) return () => {};
	const t = setTimeout(recheck, delayMs);
	return () => clearTimeout(t);
}

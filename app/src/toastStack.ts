// The toast stack's pure model (#180). No React, no DOM, so the
// "expiry is fixed at entry, never restarted by a re-render or a
// coalesce" rule is testable without a component.

import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import type { HarnessKind } from "./types.ts";

export interface ToastEntry {
	id: string;
	/** The toast's click target (#986: keys, so two daemons' toasts never merge).
	 *  Null when there is nothing to jump to: a link notice for a room that is
	 *  gone, or a refusal with no harness. */
	room: RoomKey | null;
	harness: HarnessKey | null;
	kind: HarnessKind;
	roomName: string;
	harnessName: string;
	// "waiting" lands here once L2c-1 (Claude JSONL adapter) reports
	// a `last-prompt` row → harness is awaiting user input. Rendered
	// verbatim in the toast subtitle. "error" is the D2f api_error
	// variant — red treatment plus the dim `detail` line. "permission"
	// (#86) is a harder stop than "waiting" — the harness is blocked on
	// an approval dialog, not merely at end-of-turn. "created" (#330) is
	// the receipt for a room an agent's `create_room` call opened in the
	// background — not a harness-activity transition at all, so it never
	// comes from `harnessActivity.subscribeTransitions` the way every
	// other variant does; `useAgentRoomCreated.ts` pushes it from the daemon's
	// `skein://agent-room-created` event.
	// "info" (#410) is the same kind of direct push, for a message
	// that doesn't reduce to a phase word — see `message` below.
	state: "idle" | "exited" | "waiting" | "error" | "permission" | "created" | "info";
	/** Error variant only: summary under the subtitle, e.g.
	 *  "Overloaded (529), retrying · attempt 4 of 10 · retry in 4.4s". */
	detail?: string | undefined;
	/** Permission variant only: the tool name when the adapter could
	 *  say (opencode's permission-asked event carries none). */
	tool?: string | undefined;
	/** Permission variant only: the subagent name when the dialog
	 *  belongs to one rather than the main session (#298). */
	agentType?: string | undefined;
	/** #912: the harness asks the user a question rather than for a tool
	 *  permission (permission or waiting variant). */
	question?: boolean | undefined;
	/** Waiting variant only (#277): `delegationSummary` of
	 *  `HarnessActivity.delegatedCount`, when the harness delegated
	 *  work since the user's last prompt and this end-of-turn wasn't
	 *  flushed by the ceiling/watchdog (see `waitingNote`) — there it is
	 *  `stillRunningSummary` of the overdue background tasks instead,
	 *  since Skein cannot claim anything finished. */
	delegationNote?: string | undefined;
	/** "created" variant only: the room that asked for this one, so the
	 *  toast can read "<requesterRoomName> opened <roomName>" — `roomName`
	 *  here is the NEW room, the toast's own click/navigation target, same
	 *  as every other variant. */
	requesterRoomName?: string | undefined;
	/** "info" variant only (#410): the full subtitle text, since a
	 *  one-off notice like a "Reattach telemetry" outcome doesn't
	 *  reduce to a phase word the way every other variant's `state`
	 *  does. */
	message?: string | undefined;
	/** #449: a notice about a room, not a harness: no chip and no harness name,
	 *  just `roomName` over `message`. */
	plain?: boolean | undefined;
	/** Absolute ms timestamp (Date.now()-comparable) the toast's
	 *  auto-dismiss timer expires at, fixed the moment it entered the
	 *  stack (`appendToast`). NEVER moved by a coalesce (#180) — a
	 *  toast's lifetime is measured from when it first appeared, not
	 *  from the App's latest re-render or its latest update in place.
	 *  Null for a sticky toast: it never expires. */
	expiresAt: number | null;
	/** #1110: set = sticky. It stays until the user closes it, does not count
	 *  towards the cap, and replaces an entry with the same key. */
	stickyKey?: string | undefined;
}

/** Everything a caller supplies for a brand-new toast — `expiresAt` is
 *  stamped by `appendToast`, never picked by the caller. */
export type NewToast = Omit<ToastEntry, "expiresAt">;

export const TOAST_DISMISS_MS = 6_000;
export const TOAST_MAX_VISIBLE = 5;

/// Append a new toast, stamping its `expiresAt` from `now`, and cap the
/// non-sticky ones at `TOAST_MAX_VISIBLE` — dropping the OLDEST first.
/// Sticky entries are never dropped for the cap; a new one replaces the one
/// with its `stickyKey`. Kept entries are the same object references, so a
/// later append never touches an earlier toast's `expiresAt` (#180).
export function appendToast(prev: ToastEntry[], entry: NewToast, now: number): ToastEntry[] {
	const key = entry.stickyKey;
	const expiresAt = key === undefined ? now + TOAST_DISMISS_MS : null;
	const kept = key === undefined ? prev : prev.filter((t) => t.stickyKey !== key);
	const all: ToastEntry[] = [...kept, { ...entry, expiresAt }];
	let excess = all.filter((t) => t.stickyKey === undefined).length - TOAST_MAX_VISIBLE;
	return all.filter((t) => t.stickyKey !== undefined || excess-- <= 0);
}

/// Update the toast at `index` in place with `patch`, keeping its `id`
/// and `expiresAt` — a coalesce (e.g. a retry burst refreshing an
/// api_error toast's `detail`) must not extend the toast's life (#180).
export function coalesceToast(
	prev: ToastEntry[],
	index: number,
	patch: Partial<Omit<ToastEntry, "id" | "expiresAt">>,
): ToastEntry[] {
	const existing = prev[index];
	if (!existing) return prev;
	const next = [...prev];
	next[index] = { ...existing, ...patch, id: existing.id, expiresAt: existing.expiresAt };
	return next;
}

/// Whether a click on the toast's body does anything. A sticky one closes only
/// through its close button (#1110).
export function toastBodyClickable(toast: Pick<ToastEntry, "stickyKey">): boolean {
	return toast.stickyKey === undefined;
}

/// The index of the live error toast for `harness`, or -1. A retry burst on one
/// harness coalesces onto it; another daemon's harness with the same bare id
/// never matches (#986).
export function findErrorToast(prev: readonly ToastEntry[], harness: HarnessKey): number {
	return prev.findIndex((t) => t.state === "error" && t.harness === harness);
}

/// Milliseconds remaining until `expiresAt`, clamped so a toast whose
/// expiry has already passed (a burst of renders after the timer should
/// have fired) never yields a negative `setTimeout` delay.
export function toastRemainingMs(expiresAt: number, now: number): number {
	return Math.max(0, expiresAt - now);
}

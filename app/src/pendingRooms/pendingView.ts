// Which pending-room placeholder is in the main area, and whether a room that
// just arrived takes the selection (#449). Pure: the state is the viewed
// pending id, `null` when a real room (or nothing) is shown.

import type { ActiveRoomKey } from "../roomKeys.ts";
import type { PendingRoom, PendingSettled } from "./pendingRooms.ts";

export type ViewedPending = string | null;

/** The user just pressed Create: they see the placeholder at once. */
export const started = (id: string): ViewedPending => id;

/** The user picked a real room, even the one already active. */
export const roomSwitched = (): ViewedPending => null;

export const viewRequested = (id: string): ViewedPending => id;

/**
 * The room the user can actually see: none while a placeholder card covers the
 * workspace, so the hidden room's harnesses still badge and toast (#449).
 */
export const onScreenRoom = (
	activeRoomId: ActiveRoomKey,
	placeholderShown: boolean,
): ActiveRoomKey => (placeholderShown ? "" : activeRoomId);

/**
 * An arriving room must never change a selection: it takes focus only when the
 * user is still looking at its placeholder, which the open Control Center
 * covers. A failure changes nothing, the placeholder stays to show why.
 * `notify`: the user cannot see the result and must be told.
 */
export const settled = (
	viewed: ViewedPending,
	e: PendingSettled,
	controlCenterOpen: boolean,
): { viewed: ViewedPending; activate: boolean; notify: boolean } => {
	const watching = viewed === e.id && !controlCenterOpen;
	if (e.outcome === "failed") return { viewed, activate: false, notify: !watching };
	return {
		viewed: viewed === e.id ? null : viewed,
		activate: watching,
		notify: !watching,
	};
};

export const dismissed = (viewed: ViewedPending, id: string): ViewedPending =>
	viewed === id ? null : viewed;

/**
 * The placeholder in the main area: the viewed one, if it still exists. With
 * no rooms to show instead, the first pending one stands in, so a running or
 * failed job is never hidden behind the empty state.
 */
export const shownPending = (
	pending: readonly PendingRoom[],
	viewed: ViewedPending,
	hasRooms: boolean,
): PendingRoom | null =>
	pending.find((r) => r.id === viewed) ?? (hasRooms ? null : (pending[0] ?? null));

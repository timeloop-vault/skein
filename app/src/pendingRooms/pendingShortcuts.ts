// While a pending room's card is on screen, the active room is hidden but
// still the "active" one (#449). Actions on it or its harnesses must not run
// unseen; app-level ones and room navigation keep working.

import type { ShortcutAction } from "../shortcuts.ts";

const ACTS_ON_ACTIVE_ROOM: ReadonlySet<ShortcutAction> = new Set([
	"closeRoom",
	"closeHarness",
	"addHarness",
	"files",
	"review",
	"nextHarness",
	"prevHarness",
	// Both todo scopes link the active room and harness.
	"addRoomTodo",
	"addGlobalTodo",
]);

export const shortcutBlocked = (action: ShortcutAction, viewingPending: boolean): boolean =>
	viewingPending && ACTS_ON_ACTIVE_ROOM.has(action);

// Room-level attention mark (#328): the pure half of `Room.attention`
// (see its doc comment in types.ts for why the mark lives on the room
// rather than any harness). Pure module — no React — so the "clear on
// view" rule is testable without a DOM.

import type { RoomKey } from "./daemonKeys.ts";
import type { Room } from "./types";

export interface AttentionPatch {
	room: RoomKey;
	fields: { attention: null };
}

/// #758 batch 4: the patch that clears `attention` on `activeId`, or null
/// when there is nothing to clear — no active id, the room not found, or
/// already unmarked. The daemon writes it (a JSON null removes the key);
/// the state follows `rooms-changed`, so nothing is echoed locally.
export function attentionClearPatch(
	rooms: Room[],
	activeKey: RoomKey | "" | null,
): AttentionPatch | null {
	if (!activeKey) return null;
	const target = rooms.find((r) => r.key === activeKey);
	if (!target?.attention) return null;
	return { room: activeKey, fields: { attention: null } };
}

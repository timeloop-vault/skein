// Receiving side of the pop-out messages (#493, #986). Keys are plain strings
// on the wire, so a payload from the other window is untrusted input: each
// key is validated with parseRoomKey / parseHarnessKey, and a message whose
// key does not parse is ignored (null). A key is never rebuilt from a bare id.

import { type HarnessKey, parseHarnessKey, parseRoomKey, type RoomKey } from "../daemonKeys.ts";
import type { TodoScope } from "../todos/model.ts";

function asRecord(p: unknown): Record<string, unknown> | null {
	return typeof p === "object" && p !== null ? (p as Record<string, unknown>) : null;
}

/** A focus request: the room, and the harness when one is named. A present
 *  but unparseable harness key voids the whole message. */
export function parseFocus(p: unknown): { room: RoomKey; harness?: HarnessKey } | null {
	const r = asRecord(p);
	if (!r || typeof r.roomKey !== "string") return null;
	const room = parseRoomKey(r.roomKey);
	if (room === null) return null;
	if (r.harnessKey === undefined) return { room };
	if (typeof r.harnessKey !== "string") return null;
	const harness = parseHarnessKey(r.harnessKey);
	return harness === null ? null : { room, harness };
}

/** Identifies one todo. `room` is absent for a global one and for a room todo
 *  whose room was gone; a present but unparseable `roomKey` voids the message. */
export function parseTodoRef(
	p: unknown,
): { scope: TodoScope; id: string; room?: RoomKey; rec: Record<string, unknown> } | null {
	const r = asRecord(p);
	if (!r) return null;
	if ((r.scope !== "room" && r.scope !== "global") || typeof r.id !== "string") return null;
	if (r.roomKey === undefined) return { scope: r.scope, id: r.id, rec: r };
	if (typeof r.roomKey !== "string") return null;
	const room = parseRoomKey(r.roomKey);
	return room === null ? null : { scope: r.scope, id: r.id, room, rec: r };
}

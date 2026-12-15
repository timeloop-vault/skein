// The inbound half of the rooms wire (#729, #758 batch 5): what
// `skein://rooms-changed` carries and the comparison applying it needs.
// Mirrors skein-proto; camelCase, discriminated on `type`.

import type { Room } from "./types";

export type RoomChange =
	| { type: "roomPut"; room: Room }
	| { type: "roomRemoved"; roomId: string }
	| { type: "roomsOrder"; roomIds: string[] };

export interface RoomsChanged {
	/** The client id of the command that caused the change (informational). */
	origin: string;
	changes: RoomChange[];
	/** The per-daemon event seq; absent or 0 = unstamped (always newer). */
	seq?: number;
}

export const ROOMS_CHANGED_EVENT = "skein://rooms-changed";

/** Key-order-insensitive deep equality; `undefined` and a missing key are equal. */
export function deepEqual(a: unknown, b: unknown): boolean {
	if (a === b) return true;
	if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) {
		return false;
	}
	if (Array.isArray(a) || Array.isArray(b)) {
		if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
		return a.every((v, i) => deepEqual(v, b[i]));
	}
	const ra = a as Record<string, unknown>;
	const rb = b as Record<string, unknown>;
	const keys = new Set([...Object.keys(ra), ...Object.keys(rb)]);
	for (const k of keys) {
		if (!deepEqual(ra[k], rb[k])) return false;
	}
	return true;
}

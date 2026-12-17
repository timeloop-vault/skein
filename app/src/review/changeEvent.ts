// The `skein://review-changed` event (#213) and which room it is about.
//
// A daemon's own events carry a top-level `daemon` (#986), and the webview's
// own emit after a comment write adds the same pair. Two daemons can hold a
// room with the same id, so a bare `roomId` match is not enough; an event
// without a daemon matches nothing.

import { type RoomKey, splitRoomKey } from "../daemonKeys.ts";

export interface ReviewChangedPayload {
	roomId: string;
	daemon?: string;
}

export function reviewChangedFor(payload: ReviewChangedPayload, room: RoomKey): boolean {
	const want = splitRoomKey(room);
	return payload.daemon === want.daemon && payload.roomId === want.roomId;
}

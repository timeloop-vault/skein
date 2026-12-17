// What the client must do after rooms changed under it that it did not
// make itself (#734): the daemon applies agent verbs such as close_room and
// close_harness, and `skein://rooms-changed` only delivers the records. The
// client-side follow-ups the removed `closeRoomForAgent` / `closeHarnessForAgent`
// did are derived here from the rooms before and after, so they hold for any
// change. Both parts are no-ops when this client already did them itself.

import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { type GroupKey, nextActiveAfterClose } from "./roomGroups.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";
import type { Room } from "./types.ts";

function openHarnessKeys(rooms: readonly Room[]): Set<HarnessKey> {
	const keys = new Set<HarnessKey>();
	for (const r of rooms) {
		if (r.archived) continue;
		for (const h of r.harnesses) keys.add(h.key);
	}
	return keys;
}

/** Harness ids that were live in `prev` and are gone (removed or archived) in `next`.
 *  Bare ids: the registries that forget them are still harness-id keyed (#986);
 *  the comparison itself is by key, so a same-named harness of another daemon
 *  never hides one that went. */
export function goneHarnessIds(prev: readonly Room[], next: readonly Room[]): HarnessKey[] {
	const still = openHarnessKeys(next);
	return [...openHarnessKeys(prev)].filter((key) => !still.has(key));
}

/**
 * The room key to switch to when `activeRoomId` names a room that is now
 * archived or gone, or null when the active room is fine (including "" with
 * nothing selected yet). "" means no open room is left.
 */
export function repairedActiveRoomId(
	rooms: readonly Room[],
	activeRoomId: ActiveRoomKey,
	lastUsedByGroup: ReadonlyMap<GroupKey, RoomKey>,
): ActiveRoomKey | null {
	if (activeRoomId === "") return null;
	const active = rooms.find((r) => r.key === activeRoomId);
	if (active !== undefined && !active.archived) return null;
	// Keep the closed room in the list so its neighbours resolve as they do
	// for the user's own close.
	const basis = rooms.filter((r) => !r.archived || r.key === activeRoomId);
	return nextActiveAfterClose(basis, activeRoomId, lastUsedByGroup)?.key ?? "";
}

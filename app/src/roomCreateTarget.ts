// Which daemon a new room is created on (#986). Until the host picker of a
// later issue exists: the active room's daemon when there is one, else the
// local daemon. One small pure function, so the picker replaces just this.

import { type DaemonId, daemonOfRoom } from "./daemonKeys.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";

// `fromLocalFolder` (#991): the folder came from open-from-outside (`skein .`,
// a link), so it names a path on THIS machine and the room goes to the local
// daemon whatever room is active. If the local id is not known yet this falls
// through to the normal rule, as before.
export function createTargetDaemon(
	activeRoom: ActiveRoomKey,
	local: DaemonId | null,
	fromLocalFolder = false,
): DaemonId {
	if (fromLocalFolder && local !== null) return local;
	if (activeRoom !== "") return daemonOfRoom(activeRoom);
	if (local !== null) return local;
	throw new Error("no daemon to create the room on: the local daemon has not reported its id yet");
}

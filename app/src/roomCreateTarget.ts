// Which daemon a new room is created on (#986). Until the host picker of a
// later issue exists: the active room's daemon when there is one, else the
// local daemon. One small pure function, so the picker replaces just this.

import { type DaemonId, daemonOfRoom } from "./daemonKeys.ts";
import { type HostPresenceOf, isOfflineDaemon } from "./hosts/offlineRoom.ts";
import type { ActiveRoomKey } from "./roomKeys.ts";

// `fromLocalFolder` (#991): the folder came from open-from-outside (`skein .`,
// a link), so it names a path on THIS machine and the room goes to the local
// daemon whatever room is active. If the local id is not known yet this falls
// through to the normal rule, as before.
// #989: when the active room's host is not live (a cached stub room), the
// room goes to the local daemon, so New room never aims at a host that cannot
// take it.
export function createTargetDaemon(
	activeRoom: ActiveRoomKey,
	local: DaemonId | null,
	fromLocalFolder = false,
	hostPresenceOf?: HostPresenceOf,
): DaemonId {
	if (fromLocalFolder && local !== null) return local;
	if (activeRoom !== "") {
		const daemon = daemonOfRoom(activeRoom);
		const offline = hostPresenceOf !== undefined && isOfflineDaemon(daemon, hostPresenceOf);
		if (!offline || local === null) return daemon;
	}
	if (local !== null) return local;
	throw new Error("no daemon to create the room on: the local daemon has not reported its id yet");
}

// The daemon of a pending room's whole job (#449). A form with no target ran
// its probes on the local daemon, so the worktree and every commit attempt go
// there too, never to whichever room is active by then.
export function pendingRoomDaemon(target: DaemonId | null, local: DaemonId | null): DaemonId {
	const daemon = target ?? local;
	if (daemon !== null) return daemon;
	throw new Error("no daemon to create the room on: the local daemon has not reported its id yet");
}

// The New room form's starting target (#990): the same rule as above, but a
// local id that is not known yet gives `null` instead of throwing, so the
// dialog still opens (the submit reports the error, as before).
export function initialNewRoomTarget(
	activeRoom: ActiveRoomKey,
	local: DaemonId | null,
	fromLocalFolder: boolean,
	hostPresenceOf?: HostPresenceOf,
): DaemonId | null {
	try {
		return createTargetDaemon(activeRoom, local, fromLocalFolder, hostPresenceOf);
	} catch {
		return null;
	}
}

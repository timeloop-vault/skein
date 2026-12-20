// What App renders for the active room (#989). Pure.
//
// A room with no active harness used to render nothing (a transient state:
// the app still booting or a room mid-creation, where the workspace has
// nothing to show). A stub room of a host that is not connected has no
// harnesses by design and must render the shell: the titlebar, the strip, the
// status bar and its host card are how the user reaches the host again.

import type { DaemonId } from "./daemonKeys.ts";
import { type HostPresenceOf, isOfflineRoom } from "./hosts/offlineRoom.ts";

export type ActiveRoomView = "blank" | "shell";

export function activeRoomView(
	room: { daemon: DaemonId } | undefined,
	activeHarness: unknown,
	presenceOf: HostPresenceOf,
): ActiveRoomView {
	if (!room) return "blank";
	if (activeHarness) return "shell";
	return isOfflineRoom(room, presenceOf) ? "shell" : "blank";
}

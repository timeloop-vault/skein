import { useState } from "react";
import type { DaemonId } from "./daemonKeys.ts";

// The daemon the New room form targets (#990): every probe and the one
// worktree write go to it. `null` only while the local daemon's id is not
// known yet and nothing else named one; probes then go to the local daemon,
// as before, and the submit reports the missing id.
export const useNewRoomTarget = (initial: DaemonId | null) => {
	const [target, setTarget] = useState<DaemonId | null>(initial);
	return { target, setTarget };
};

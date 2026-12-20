// The New room form's view of the remembered choices (#990): everything it
// looks up (defaults, branch template, recent folders) is the CURRENT
// target's, so it follows `setTarget`.

import { useMemo } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { localDaemonId } from "../localDaemon.ts";
import { type NewRoomMemory, type RecentFolder, recentFolders } from "../prefs.ts";
import { memoryForDaemon } from "./scopedMemory.ts";

export function useScopedMemory(
	memory: NewRoomMemory,
	target: DaemonId | null,
): { scoped: NewRoomMemory; recent: RecentFolder[] } {
	return useMemo(() => {
		const scoped = memoryForDaemon(memory, target, localDaemonId());
		return { scoped, recent: recentFolders(scoped) };
	}, [memory, target]);
}

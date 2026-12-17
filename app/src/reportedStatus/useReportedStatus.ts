import { useEffect, useSyncExternalStore } from "react";
import type { DaemonId, HarnessKey, RoomKey } from "../daemonKeys.ts";
import { type ReportRoom, reportForHarness } from "./forRoom.ts";
import type { VisibleReport } from "./model.ts";
import { reportedStatus } from "./store.ts";
import { turnStarts } from "./turnStarts.ts";

/// The newest `status:` mail per room, re-rendering when it changes.
export function useReportedStatuses(): ReadonlyMap<RoomKey, { body: string; createdMs: number }> {
	return useSyncExternalStore(reportedStatus.subscribe, reportedStatus.getAll);
}

/// The visible report for one harness (null unless it is its room's reporting
/// harness), re-rendering when the store changes or any harness starts a turn.
export function useReportedFor(
	room: ReportRoom & { key: RoomKey },
	harness: HarnessKey,
): VisibleReport | null {
	const rows = useReportedStatuses();
	useSyncExternalStore(turnStarts.subscribe, turnStarts.version);
	return reportForHarness(room, harness, rows.get(room.key), turnStarts.get);
}

/// Tells the store which daemons hold rooms: it asks each of them once for
/// its latest status mail per room.
export function useReportedDaemons(rooms: readonly { daemon: DaemonId }[]): void {
	const ids = [...new Set(rooms.map((r) => r.daemon))].sort();
	const joined = ids.join(",");
	// biome-ignore lint/correctness/useExhaustiveDependencies: `joined` is the value of `ids`; a new array with the same ids must not re-run it
	useEffect(() => reportedStatus.setDaemons(ids), [joined]);
}

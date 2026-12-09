import { useSyncExternalStore } from "react";
import { type ReportRoom, reportForHarness } from "./forRoom.ts";
import type { VisibleReport } from "./model.ts";
import { reportedStatus } from "./store.ts";
import { turnStarts } from "./turnStarts.ts";

/// The newest `status:` mail per room, re-rendering when it changes.
export function useReportedStatuses(): ReadonlyMap<string, { body: string; createdMs: number }> {
	return useSyncExternalStore(reportedStatus.subscribe, reportedStatus.getAll);
}

/// The visible report for one harness (null unless it is its room's reporting
/// harness), re-rendering when the store changes or any harness starts a turn.
export function useReportedFor(
	room: ReportRoom & { id: string },
	harnessId: string,
): VisibleReport | null {
	const rows = useReportedStatuses();
	useSyncExternalStore(turnStarts.subscribe, turnStarts.version);
	return reportForHarness(room, harnessId, rows.get(room.id), turnStarts.get);
}

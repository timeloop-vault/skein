// The report for a harness key from the live stores, for the plain-DOM
// popovers (#913). React code uses `useReportedFor` instead.

import type { HarnessKey, RoomKey } from "../daemonKeys.ts";
import { type ReportRoom, reportForHarness } from "./forRoom.ts";
import type { VisibleReport } from "./model.ts";
import { reportedStatus } from "./store.ts";
import { turnStarts } from "./turnStarts.ts";

export function liveReportForHarness(
	rooms: readonly (ReportRoom & { key: RoomKey })[],
	harness: HarnessKey,
): VisibleReport | null {
	const room = rooms.find((r) => r.harnesses.some((h) => h.key === harness));
	if (!room) return null;
	return reportForHarness(room, harness, reportedStatus.get(room.key), turnStarts.get);
}

/// Re-run when either input changes; returns the unsubscribe.
export function subscribeReportInputs(fn: () => void): () => void {
	const a = reportedStatus.subscribe(fn);
	const b = turnStarts.subscribe(fn);
	return () => {
		a();
		b();
	};
}

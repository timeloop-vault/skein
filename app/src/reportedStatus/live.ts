// The report for a harness id from the live stores, for the plain-DOM
// popovers (#913). React code uses `useReportedFor` instead.

import { type ReportRoom, reportForHarness } from "./forRoom.ts";
import type { VisibleReport } from "./model.ts";
import { reportedStatus } from "./store.ts";
import { turnStarts } from "./turnStarts.ts";

export function liveReportForHarness(
	rooms: readonly (ReportRoom & { id: string })[],
	harnessId: string,
): VisibleReport | null {
	const room = rooms.find((r) => r.harnesses.some((h) => h.id === harnessId));
	if (!room) return null;
	return reportForHarness(room, harnessId, reportedStatus.get(room.id), turnStarts.get);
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

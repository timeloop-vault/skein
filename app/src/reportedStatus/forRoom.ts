// Pure resolver: which harness of a room shows its reported status, and
// whether the report is still visible (#913). The activity lookup is injected.

import type { HarnessKey } from "../daemonKeys.ts";
import { canReadMail } from "./canReadMail.ts";
import { reportingHarnessId, type VisibleReport, visibleReport } from "./model.ts";

export interface ReportRoom {
	archived?: number | undefined;
	harnesses: readonly { id: string; key: HarnessKey; kind: string }[];
}

type Row = { body: string; createdMs: number } | undefined;
type TurnStartLookup = (key: HarnessKey) => number | null | undefined;

/// The room's visible report, staleness judged against EVERY harness's turn start.
export function reportForRoom(
	room: ReportRoom,
	row: Row,
	getTurnStartedAt: TurnStartLookup,
): VisibleReport | null {
	return visibleReport(
		row,
		room.harnesses.map((h) => getTurnStartedAt(h.key)),
		room.archived !== undefined,
	);
}

/// The report for one harness: only the room's reporting harness carries it.
export function reportForHarness(
	room: ReportRoom,
	harness: HarnessKey,
	row: Row,
	getTurnStartedAt: TurnStartLookup,
): VisibleReport | null {
	const lead = reportingHarnessId(room.harnesses, canReadMail);
	if (lead === null || room.harnesses.find((h) => h.id === lead)?.key !== harness) {
		return null;
	}
	return reportForRoom(room, row, getTurnStartedAt);
}

// Reported status (#913): the `status: <state> — <task>` line a room mails to
// the room that opened it. Pure, no React, no Tauri.

export interface ParsedStatusLine {
	state: string;
	task: string;
	line: string;
}

/// One row of `mail_last_status_by_room`: the newest status mail per sender room.
export interface LastStatusRow {
	roomId: string;
	body: string;
	createdMs: number;
}

export type ReportedState = "started" | "blocked" | "review" | "landed" | "done";

export interface VisibleReport {
	state: ReportedState;
	task: string;
	createdMs: number;
}

const REPORTED_STATES: readonly string[] = ["started", "blocked", "review", "landed", "done"];

export const STATUS_RE = /^status:\s*(.+?)(?:(?:\s*(?:—|--)\s*|\s+-\s+)(.*))?$/i;

/// Parse a first line of the form `status: <state> — <task>` (also
/// ` - ` and `--` as separators; the task part may be absent). `null` when it is not a status line.
export function parseStatusLine(body: string): ParsedStatusLine | null {
	const line = (body.split(/\r?\n/, 1)[0] ?? "").trim();
	const m = STATUS_RE.exec(line);
	if (!m) {
		return null;
	}
	const state = (m[1] ?? "").trim().toLowerCase();
	if (!state) {
		return null;
	}
	return { state, task: (m[2] ?? "").trim(), line };
}

export function isReportedState(state: string): state is ReportedState {
	return REPORTED_STATES.includes(state);
}

export function reportedWording(state: ReportedState): string {
	return state === "review" ? "ready for review" : state;
}

export function reportedChipSuffix(state: ReportedState): string {
	return `reported ${reportedWording(state)}`;
}

/// `"<phaseLabel> · reported <wording>"`, or the label unchanged without a report.
export function appendReported(phaseLabel: string, state: ReportedState | null): string {
	return state === null ? phaseLabel : `${phaseLabel} · ${reportedChipSuffix(state)}`;
}

/// A status line is stale once any harness started a new turn after it.
/// Strict: a turn start at the same millisecond does not supersede.
export function isSuperseded(
	createdMs: number,
	turnStartedAts: Iterable<number | null | undefined>,
): boolean {
	for (const t of turnStartedAts) {
		if (t !== null && t !== undefined && createdMs < t) {
			return true;
		}
	}
	return false;
}

/// Mirrors `mail_lead_harness` (skein-daemon agent_api/verbs/mail_routing.rs): the
/// first harness in room order that can read mail. `canReadMail` is supplied by
/// the caller, since the daemon's rule also reads settings the webview lacks.
export function reportingHarnessId(
	harnesses: readonly { id: string; kind: string }[],
	canReadMail: (kind: string) => boolean,
): string | null {
	return harnesses.find((h) => canReadMail(h.kind))?.id ?? null;
}

/// What to show for a room's report; null for no row, an archived room, an
/// unknown state word, or a report a later turn superseded.
export function visibleReport(
	row: { body: string; createdMs: number } | undefined,
	turnStartedAts: Iterable<number | null | undefined>,
	archived: boolean,
): VisibleReport | null {
	if (!row || archived) {
		return null;
	}
	const parsed = parseStatusLine(row.body);
	if (!parsed || !isReportedState(parsed.state)) {
		return null;
	}
	if (isSuperseded(row.createdMs, turnStartedAts)) {
		return null;
	}
	return { state: parsed.state, task: parsed.task, createdMs: row.createdMs };
}

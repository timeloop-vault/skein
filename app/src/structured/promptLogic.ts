// Pure helpers for the structured view's header, permission dock and prompt
// box (#938): slash-command filtering, option styling, the context meter's
// numbers and turn-end detection.

import type { AvailableCommand } from "./types.ts";

export interface SlashMatch {
	command: AvailableCommand;
	/** Index and length of the typed part within the name, drawn bold. */
	at: number;
	len: number;
}

/** True while the text is a bare `/word`: completion is on, until a space. */
export function isSlashInput(text: string): boolean {
	return text.startsWith("/") && !/\s/.test(text);
}

/** Prefix matches first, then substring matches, each in the given order. */
export function slashMatches(text: string, commands: AvailableCommand[]): SlashMatch[] {
	if (!isSlashInput(text)) return [];
	const q = text.slice(1).toLowerCase();
	const prefix: SlashMatch[] = [];
	const inner: SlashMatch[] = [];
	for (const command of commands) {
		const at = command.name.toLowerCase().indexOf(q);
		if (at === 0) prefix.push({ command, at, len: q.length });
		else if (at > 0) inner.push({ command, at, len: q.length });
	}
	return [...prefix, ...inner];
}

export type OptionStyle = "allow-once" | "allow-always" | "reject" | "other";

/** Styling by the agent's own option kind; an unknown kind stays neutral. */
export function optionStyle(kind: string): OptionStyle {
	if (kind === "allow_once") return "allow-once";
	if (kind === "allow_always") return "allow-always";
	if (kind === "reject_once" || kind === "reject_always") return "reject";
	return "other";
}

export function fmtK(n: number): string {
	return n >= 1000 ? `${Math.round(n / 1000)}k` : String(n);
}

export interface MeterReading {
	pct: number;
	level: "" | "warn" | "err";
}

/** Null when there is nothing to draw (no size yet). */
export function meterReading(used: number, size: number): MeterReading | null {
	if (!(size > 0)) return null;
	const pct = Math.round((used / size) * 100);
	return { pct, level: pct >= 90 ? "err" : pct >= 70 ? "warn" : "" };
}

/** The stop reason when a turn just ended (active true -> false), else null. */
export function turnEnd(
	wasActive: boolean,
	isActive: boolean,
	lastStopReason: string | null,
): string | null {
	return wasActive && !isActive ? (lastStopReason ?? "end_turn") : null;
}

/** Phases in which the daemon's send gate is expected to accept a prompt. */
export function isSafePhase(phase: string | undefined): boolean {
	return phase === "waiting" || phase === "idle";
}

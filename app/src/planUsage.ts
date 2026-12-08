// Plan usage (#900): the Claude subscription limit windows the daemon last
// heard about, as a pure view model. No React, no Tauri. Window keys are not
// a fixed set, so an unknown key renders under its own name.

export interface PlanUsageWindow {
	key: string;
	usedPercentage: number;
	/// Unix epoch SECONDS.
	resetsAt?: number;
	usedUsd?: number;
	limitUsd?: number;
	period?: string;
}

export interface PlanUsage {
	windows: PlanUsageWindow[];
	reportedAtMs: number;
	harnessId?: string;
}

export type PlanLevel = "ok" | "warn" | "high";

export interface PlanUsageItem {
	key: string;
	label: string;
	percent: string;
	level: PlanLevel;
	reset: string | null;
}

export type PlanUsageView =
	| { state: "unknown" }
	| { state: "empty"; age: string | null }
	| { state: "windows"; items: PlanUsageItem[]; age: string | null };

export const STALE_AFTER_MS = 10 * 60_000;
const WARN_AT = 75;
const HIGH_AT = 90;

const spaced = (s: string): string => s.replaceAll("_", " ");

export function windowLabel(key: string): string {
	if (key === "five_hour") return "5h";
	if (key === "seven_day") return "week";
	if (key === "spend_limit") return "spend";
	if (key.startsWith("seven_day_")) return `week · ${spaced(key.slice("seven_day_".length))}`;
	if (key.startsWith("five_hour_")) return `5h · ${spaced(key.slice("five_hour_".length))}`;
	return spaced(key);
}

/// Windows whose reset moment has not passed yet (no `resetsAt` = keep).
export function liveWindows(usage: PlanUsage, nowMs: number): PlanUsageWindow[] {
	return usage.windows.filter((w) => w.resetsAt === undefined || w.resetsAt * 1000 > nowMs);
}

export function formatPercent(p: number): string {
	return `${Math.round(p)}%`;
}

export function level(usedPercentage: number): PlanLevel {
	if (usedPercentage >= HIGH_AT) return "high";
	if (usedPercentage >= WARN_AT) return "warn";
	return "ok";
}

export function resetText(resetsAt: number, nowMs: number): string {
	const mins = Math.max(0, Math.floor((resetsAt * 1000 - nowMs) / 60_000));
	const days = Math.floor(mins / 1440);
	const hours = Math.floor((mins % 1440) / 60);
	const m = mins % 60;
	if (days > 0) return `resets in ${days}d ${hours}h`;
	if (hours > 0) return `resets in ${hours}h ${m}m`;
	return `resets in ${m}m`;
}

/// Null while fresh; "as of 12m ago" / "as of 3h ago" once stale.
export function ageText(reportedAtMs: number, nowMs: number): string | null {
	const ms = nowMs - reportedAtMs;
	if (ms < STALE_AFTER_MS) return null;
	const mins = Math.floor(ms / 60_000);
	if (mins < 60) return `as of ${mins}m ago`;
	return `as of ${Math.floor(mins / 60)}h ago`;
}

export function describe(usage: PlanUsage | null, nowMs: number): PlanUsageView {
	if (!usage) return { state: "unknown" };
	const age = ageText(usage.reportedAtMs, nowMs);
	const live = liveWindows(usage, nowMs);
	if (live.length === 0) return { state: "empty", age };
	return {
		state: "windows",
		age,
		items: live.map((w) => ({
			key: w.key,
			label: windowLabel(w.key),
			percent: formatPercent(w.usedPercentage),
			level: level(w.usedPercentage),
			reset: w.resetsAt === undefined ? null : resetText(w.resetsAt, nowMs),
		})),
	};
}

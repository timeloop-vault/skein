import { expect, it, describe as suite } from "vitest";
import {
	ageText,
	describe,
	formatPercent,
	level,
	liveWindows,
	type PlanUsage,
	resetText,
	windowLabel,
} from "./planUsage.ts";

const NOW = 1_800_000_000_000;
const MIN = 60_000;
const secs = (ms: number) => Math.floor(ms / 1000);

suite("windowLabel", () => {
	it("names the known keys", () => {
		expect(windowLabel("five_hour")).toBe("5h");
		expect(windowLabel("seven_day")).toBe("week");
		expect(windowLabel("spend_limit")).toBe("spend");
	});
	it("qualifies prefixed keys", () => {
		expect(windowLabel("seven_day_fable")).toBe("week · fable");
		expect(windowLabel("seven_day_big_model")).toBe("week · big model");
		expect(windowLabel("five_hour_x")).toBe("5h · x");
	});
	it("falls back to the key", () => {
		expect(windowLabel("some_new_window")).toBe("some new window");
	});
});

suite("liveWindows", () => {
	it("drops expired windows and keeps those without a reset", () => {
		const usage: PlanUsage = {
			reportedAtMs: NOW,
			windows: [
				{ key: "a", usedPercentage: 1, resetsAt: secs(NOW) - 1 },
				{ key: "b", usedPercentage: 1, resetsAt: secs(NOW) + 60 },
				{ key: "c", usedPercentage: 1 },
			],
		};
		expect(liveWindows(usage, NOW).map((w) => w.key)).toEqual(["b", "c"]);
	});
});

suite("formatPercent", () => {
	it("rounds", () => {
		expect(formatPercent(23)).toBe("23%");
		expect(formatPercent(99.6)).toBe("100%");
		expect(formatPercent(0.2)).toBe("0%");
	});
	it("shows values over 100 as is", () => {
		expect(formatPercent(130)).toBe("130%");
	});
});

suite("resetText", () => {
	it("formats days, hours and minutes", () => {
		const at = (ms: number) => secs(NOW + ms);
		expect(resetText(at(3 * 86_400_000 + 4 * 3_600_000 + 5 * MIN), NOW)).toBe("resets in 3d 4h");
		expect(resetText(at(2 * 3_600_000 + 10 * MIN), NOW)).toBe("resets in 2h 10m");
		expect(resetText(at(12 * MIN), NOW)).toBe("resets in 12m");
		expect(resetText(at(-5 * MIN), NOW)).toBe("resets in 0m");
	});
});

suite("ageText", () => {
	it("is null while fresh", () => {
		expect(ageText(NOW - 9 * MIN, NOW)).toBeNull();
	});
	it("reports minutes then hours once stale", () => {
		expect(ageText(NOW - 10 * MIN, NOW)).toBe("as of 10m ago");
		expect(ageText(NOW - 12 * MIN, NOW)).toBe("as of 12m ago");
		expect(ageText(NOW - 3 * 60 * MIN, NOW)).toBe("as of 3h ago");
	});
});

suite("level", () => {
	it("thresholds", () => {
		expect(level(74.9)).toBe("ok");
		expect(level(75)).toBe("warn");
		expect(level(89.9)).toBe("warn");
		expect(level(90)).toBe("high");
	});
});

suite("describe", () => {
	it("unknown when nothing was reported", () => {
		expect(describe(null, NOW)).toEqual({ state: "unknown" });
	});
	it("empty when no window is live", () => {
		const usage: PlanUsage = {
			reportedAtMs: NOW - 20 * MIN,
			windows: [{ key: "seven_day", usedPercentage: 5, resetsAt: secs(NOW) - 10 }],
		};
		expect(describe(usage, NOW)).toEqual({ state: "empty", age: "as of 20m ago" });
		expect(describe({ reportedAtMs: NOW, windows: [] }, NOW)).toEqual({
			state: "empty",
			age: null,
		});
	});
	it("lists live windows", () => {
		const usage: PlanUsage = {
			reportedAtMs: NOW,
			windows: [{ key: "seven_day", usedPercentage: 23, resetsAt: secs(NOW) + 3 * 86_400 }],
		};
		expect(describe(usage, NOW)).toEqual({
			state: "windows",
			age: null,
			items: [
				{
					key: "seven_day",
					label: "week",
					percent: "23%",
					level: "ok",
					reset: "resets in 3d 0h",
				},
			],
		});
	});
});

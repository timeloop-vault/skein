import { describe, expect, it } from "vitest";
import { isSafePhase, meterReading, optionStyle, slashMatches, turnEnd } from "./promptLogic.ts";

const cmds = [
	{ name: "compact", description: "" },
	{ name: "context", description: "" },
	{ name: "recompact", description: "" },
	{ name: "help", description: "" },
];

describe("slashMatches", () => {
	it("lists prefix matches before inner ones", () => {
		const m = slashMatches("/co", cmds);
		expect(m.map((x) => x.command.name)).toEqual(["compact", "context", "recompact"]);
		expect(m[2]).toMatchObject({ at: 2, len: 2 });
	});
	it("lists everything for a bare slash", () => {
		expect(slashMatches("/", cmds)).toHaveLength(4);
	});
	it("is off for plain text and after a space", () => {
		expect(slashMatches("co", cmds)).toEqual([]);
		expect(slashMatches("/compact now", cmds)).toEqual([]);
	});
});

describe("optionStyle", () => {
	it("maps the agent's kinds, unknown stays neutral", () => {
		expect(optionStyle("allow_once")).toBe("allow-once");
		expect(optionStyle("allow_always")).toBe("allow-always");
		expect(optionStyle("reject_once")).toBe("reject");
		expect(optionStyle("reject_always")).toBe("reject");
		expect(optionStyle("something_new")).toBe("other");
	});
});

describe("meterReading", () => {
	it("computes percent and level", () => {
		expect(meterReading(50, 100)).toEqual({ pct: 50, level: "" });
		expect(meterReading(75, 100)?.level).toBe("warn");
		expect(meterReading(95, 100)?.level).toBe("err");
	});
	it("is null without a size", () => {
		expect(meterReading(5, 0)).toBeNull();
	});
});

describe("turnEnd", () => {
	it("fires on the active to idle edge only", () => {
		expect(turnEnd(true, false, "cancelled")).toBe("cancelled");
		expect(turnEnd(true, false, null)).toBe("end_turn");
		expect(turnEnd(false, false, "x")).toBeNull();
		expect(turnEnd(true, true, "x")).toBeNull();
	});
});

describe("isSafePhase", () => {
	it("is waiting or idle", () => {
		expect(isSafePhase("waiting")).toBe(true);
		expect(isSafePhase("idle")).toBe(true);
		expect(isSafePhase("running")).toBe(false);
		expect(isSafePhase(undefined)).toBe(false);
	});
});

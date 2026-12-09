import { describe, expect, it } from "vitest";
import {
	appendReported,
	isReportedState,
	isSuperseded,
	parseStatusLine,
	reportedChipSuffix,
	reportedWording,
	reportingHarnessId,
	visibleReport,
} from "./model.ts";

describe("parseStatusLine", () => {
	it.each(["started", "blocked", "review", "landed", "done"])("parses %s", (s) => {
		expect(parseStatusLine(`status: ${s} — the task`)).toEqual({
			state: s,
			task: "the task",
			line: `status: ${s} — the task`,
		});
	});

	it("keeps an unknown state word as a string", () => {
		expect(parseStatusLine("status: working — x")?.state).toBe("working");
		expect(isReportedState("working")).toBe(false);
	});

	it("rejects a non-status body", () => {
		expect(parseStatusLine("hello")).toBeNull();
		expect(parseStatusLine("done\nstatus: blocked — x")).toBeNull();
	});

	it("reads only the first line of a multi-line body", () => {
		const p = parseStatusLine("status: review — a — b\nmore text");
		expect(p?.state).toBe("review");
		expect(p?.task).toBe("a — b");
	});
});

describe("wording", () => {
	it("words each state", () => {
		expect(reportedWording("started")).toBe("started");
		expect(reportedWording("blocked")).toBe("blocked");
		expect(reportedWording("review")).toBe("ready for review");
		expect(reportedWording("landed")).toBe("landed");
		expect(reportedWording("done")).toBe("done");
	});

	it("builds the chip suffix and the appended label", () => {
		expect(reportedChipSuffix("review")).toBe("reported ready for review");
		expect(appendReported("idle", "done")).toBe("idle · reported done");
		expect(appendReported("idle", null)).toBe("idle");
	});
});

describe("isSuperseded", () => {
	it("is true when any turn started later", () => {
		expect(isSuperseded(100, [null, 50, 101])).toBe(true);
	});
	it("is false for an equal or earlier turn start, or none", () => {
		expect(isSuperseded(100, [100, 99, undefined, null])).toBe(false);
		expect(isSuperseded(100, [])).toBe(false);
	});
});

describe("reportingHarnessId", () => {
	const canRead = (k: string) => k !== "shell";
	it("skips a non-mail kind first in order", () => {
		expect(
			reportingHarnessId(
				[
					{ id: "a", kind: "shell" },
					{ id: "b", kind: "claude" },
					{ id: "c", kind: "opencode" },
				],
				canRead,
			),
		).toBe("b");
	});
	it("is null for an empty room or no mail-capable harness", () => {
		expect(reportingHarnessId([], canRead)).toBeNull();
		expect(reportingHarnessId([{ id: "a", kind: "shell" }], canRead)).toBeNull();
	});
});

describe("visibleReport", () => {
	const row = { body: "status: review — ship it", createdMs: 100 };
	it("returns the report on the happy path", () => {
		expect(visibleReport(row, [50, null], false)).toEqual({
			state: "review",
			task: "ship it",
			createdMs: 100,
		});
	});
	it("is null without a row, for an archived room, an unknown state or a superseded one", () => {
		expect(visibleReport(undefined, [], false)).toBeNull();
		expect(visibleReport(row, [], true)).toBeNull();
		expect(visibleReport({ body: "status: working — x", createdMs: 100 }, [], false)).toBeNull();
		expect(visibleReport({ body: "hello", createdMs: 100 }, [], false)).toBeNull();
		expect(visibleReport(row, [200], false)).toBeNull();
	});
});

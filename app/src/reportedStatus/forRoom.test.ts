import { describe, expect, it } from "vitest";
import { reportForHarness, reportForRoom } from "./forRoom.ts";

const row = { body: "status: review — add the thing", createdMs: 1000 };
const room = {
	archived: undefined,
	harnesses: [
		{ id: "sh", kind: "shell" },
		{ id: "fi", kind: "files" },
		{ id: "c1", kind: "claude" },
		{ id: "o1", kind: "opencode" },
	],
};
const none = () => null;

describe("reportForHarness", () => {
	it("happy path: the first mail-capable harness carries it", () => {
		expect(reportForHarness(room, "c1", row, none)).toEqual({
			state: "review",
			task: "add the thing",
			createdMs: 1000,
		});
	});
	it("a non-lead harness gets null", () => {
		expect(reportForHarness(room, "o1", row, none)).toBeNull();
	});
	it("shell and files harnesses first in order are skipped, and carry nothing", () => {
		expect(reportForHarness(room, "sh", row, none)).toBeNull();
		expect(reportForHarness(room, "fi", row, none)).toBeNull();
	});
	it("a room with no mail-capable harness shows nothing", () => {
		const r = { harnesses: [{ id: "sh", kind: "shell" }] };
		expect(reportForHarness(r, "sh", row, none)).toBeNull();
	});
	it("is superseded by another harness's later turn", () => {
		const turn = (id: string) => (id === "o1" ? 2000 : null);
		expect(reportForHarness(room, "c1", row, turn)).toBeNull();
	});
	it("an earlier turn start does not supersede", () => {
		expect(reportForHarness(room, "c1", row, () => 500)).not.toBeNull();
	});
	it("an archived room shows none", () => {
		expect(reportForHarness({ ...room, archived: 123 }, "c1", row, none)).toBeNull();
	});
	it("no row or an unknown state word shows none", () => {
		expect(reportForHarness(room, "c1", undefined, none)).toBeNull();
		expect(
			reportForHarness(room, "c1", { body: "status: wat — x", createdMs: 1 }, none),
		).toBeNull();
	});
});

describe("reportForRoom", () => {
	it("does not depend on which harness leads", () => {
		expect(reportForRoom(room, row, none)?.state).toBe("review");
	});
});

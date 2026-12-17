import { describe, expect, it } from "vitest";
import { hk } from "../phaseTestSupport.ts";
import { reportForHarness, reportForRoom } from "./forRoom.ts";

const row = { body: "status: review — add the thing", createdMs: 1000 };
const room = {
	archived: undefined,
	harnesses: [
		{ id: "sh", key: hk("sh"), kind: "shell" },
		{ id: "fi", key: hk("fi"), kind: "files" },
		{ id: "c1", key: hk("c1"), kind: "claude" },
		{ id: "o1", key: hk("o1"), kind: "opencode" },
	],
};
const none = () => null;

describe("reportForHarness", () => {
	it("happy path: the first mail-capable harness carries it", () => {
		expect(reportForHarness(room, hk("c1"), row, none)).toEqual({
			state: "review",
			task: "add the thing",
			createdMs: 1000,
		});
	});
	it("a non-lead harness gets null", () => {
		expect(reportForHarness(room, hk("o1"), row, none)).toBeNull();
	});
	it("shell and files harnesses first in order are skipped, and carry nothing", () => {
		expect(reportForHarness(room, hk("sh"), row, none)).toBeNull();
		expect(reportForHarness(room, hk("fi"), row, none)).toBeNull();
	});
	it("a room with no mail-capable harness shows nothing", () => {
		const r = { harnesses: [{ id: "sh", key: hk("sh"), kind: "shell" }] };
		expect(reportForHarness(r, hk("sh"), row, none)).toBeNull();
	});
	it("is superseded by another harness's later turn", () => {
		const turn = (key: string) => (key === hk("o1") ? 2000 : null);
		expect(reportForHarness(room, hk("c1"), row, turn)).toBeNull();
	});
	it("an earlier turn start does not supersede", () => {
		expect(reportForHarness(room, hk("c1"), row, () => 500)).not.toBeNull();
	});
	it("an archived room shows none", () => {
		expect(reportForHarness({ ...room, archived: 123 }, hk("c1"), row, none)).toBeNull();
	});
	it("no row or an unknown state word shows none", () => {
		expect(reportForHarness(room, hk("c1"), undefined, none)).toBeNull();
		expect(
			reportForHarness(room, hk("c1"), { body: "status: wat — x", createdMs: 1 }, none),
		).toBeNull();
	});
});

describe("reportForRoom", () => {
	it("does not depend on which harness leads", () => {
		expect(reportForRoom(room, row, none)?.state).toBe("review");
	});
});

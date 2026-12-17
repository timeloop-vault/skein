import { afterEach, describe, expect, it } from "vitest";
import { roomKey } from "./daemonKeys.ts";
import { hk } from "./phaseTestSupport.ts";
import { adoptionDecision, startupAdoption, startupCandidate } from "./startupAdoption";
import { TEST_DAEMON } from "./testDaemon.ts";

describe("startupCandidate", () => {
	const cases: Array<[string, string | undefined, object, string | null]> = [
		["different startup id", "A", { source: "startup", sessionId: "B" }, "B"],
		["same id", "A", { source: "startup", sessionId: "A" }, null],
		["no bound session", undefined, { source: "startup", sessionId: "B" }, null],
		["not startup", "A", { source: "clear", sessionId: "B" }, null],
		["missing source", "A", { sessionId: "B" }, null],
		["empty id", "A", { source: "startup", sessionId: "" }, null],
		["null id", "A", { source: "startup", sessionId: null }, null],
		["missing id", "A", { source: "startup" }, null],
	];
	it.each(cases)("%s", (_n, current, payload, want) => {
		expect(startupCandidate(current, payload)).toBe(want);
	});
});

describe("adoptionDecision", () => {
	const cases: Array<[boolean, boolean, string]> = [
		[true, true, "drop"],
		[true, false, "drop"],
		[false, true, "adopt"],
		[false, false, "wait"],
	];
	it.each(cases)("bound=%s candidate=%s -> %s", (b, c, want) => {
		expect(adoptionDecision(b, c)).toBe(want);
	});
});

describe("startupAdoption registry", () => {
	afterEach(() => {
		for (const id of startupAdoption.harnessIds()) startupAdoption.forget(id);
	});

	it("is empty by default", () => {
		expect(startupAdoption.pending(hk("h"))).toBeNull();
		expect(startupAdoption.harnessIds()).toEqual([]);
	});

	it("notes and dedupes candidates", () => {
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "B");
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "B");
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "C");
		expect(startupAdoption.pending(hk("h"))).toEqual({
			room: roomKey(TEST_DAEMON, "r"),
			bound: "A",
			candidates: ["B", "C"],
		});
		expect(startupAdoption.harnessIds()).toEqual([hk("h")]);
	});

	it("replaces the entry when bound differs", () => {
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "B");
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "X", "C");
		expect(startupAdoption.pending(hk("h"))).toEqual({
			room: roomKey(TEST_DAEMON, "r"),
			bound: "X",
			candidates: ["C"],
		});
	});

	it("drop removes one candidate and the entry when empty", () => {
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "B");
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "C");
		startupAdoption.drop(hk("h"), "B");
		expect(startupAdoption.pending(hk("h"))?.candidates).toEqual(["C"]);
		startupAdoption.drop(hk("h"), "C");
		expect(startupAdoption.pending(hk("h"))).toBeNull();
		startupAdoption.drop(hk("h"), "C");
	});

	it("forget removes the entry", () => {
		startupAdoption.note(hk("h"), roomKey(TEST_DAEMON, "r"), "A", "B");
		startupAdoption.forget(hk("h"));
		expect(startupAdoption.pending(hk("h"))).toBeNull();
	});
});

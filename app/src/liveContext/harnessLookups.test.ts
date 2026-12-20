import { describe, expect, it } from "vitest";
import { harnessKey } from "../daemonKeys.ts";
import { TEST_DAEMON } from "../testDaemon.ts";
import { makeHarnessKindOf, makeHarnessNameOf, UNKNOWN_HARNESS_NAME } from "./harnessLookups.ts";

const hk = (id: string) => harnessKey(TEST_DAEMON, id);
const harnesses = [{ key: hk("h1"), kind: "opencode" as const, name: "Main" }];

describe("makeHarnessKindOf", () => {
	const kindOf = makeHarnessKindOf(TEST_DAEMON, harnesses);
	it.each([
		["", "claude", "claude"],
		["", null, null],
		["", undefined, null],
		["", "nonsense", null],
		["h1", null, "opencode"],
		["h1", "claude", "claude"],
		["gone", null, null],
		["gone", "claude", "claude"],
	])("id %j stored %j gives %j", (id, stored, expected) => {
		expect(kindOf(id, stored)).toBe(expected);
	});
	it("a message_out row with an empty harnessId does not throw", () => {
		expect(() => kindOf("", "claude")).not.toThrow();
	});
});

describe("makeHarnessNameOf", () => {
	const nameOf = makeHarnessNameOf(TEST_DAEMON, harnesses);
	it.each([
		["", UNKNOWN_HARNESS_NAME],
		["h1", "Main"],
		["gone", "gone"],
	])("id %j gives %j", (id, expected) => {
		expect(nameOf(id)).toBe(expected);
	});
});

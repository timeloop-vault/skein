import { describe, expect, it } from "vitest";
import { harnessKey, roomKey } from "./daemonKeys.ts";
import { activeHarnessKeyOf, toClientRoom, toWireHarness, toWireRoom } from "./roomKeys.ts";
import { TEST_DAEMON } from "./testDaemon.ts";
import type { WireRoom } from "./types.ts";

const wire = {
	id: "r1",
	name: "r1",
	task: "t",
	status: "idle",
	badge: 0,
	harnesses: [{ id: "h1", kind: "claude", name: "h1", status: "idle", model: "", tokens: "0" }],
	activeHarnessId: "h1",
	cwd: "/x",
} as WireRoom;

describe("room key converters", () => {
	it("toClientRoom adds the keys and the daemon, keeping the bare ids", () => {
		const r = toClientRoom(TEST_DAEMON, wire);
		expect(r.id).toBe("r1");
		expect(r.daemon).toBe(TEST_DAEMON);
		expect(r.key).toBe(roomKey(TEST_DAEMON, "r1"));
		expect(r.harnesses[0]?.id).toBe("h1");
		expect(r.harnesses[0]?.key).toBe(harnessKey(TEST_DAEMON, "h1"));
	});

	it("toWireRoom round-trips with no key or daemon anywhere", () => {
		const back = toWireRoom(toClientRoom(TEST_DAEMON, wire));
		expect(back).toEqual(wire);
		expect(Object.keys(back)).not.toContain("key");
		expect(Object.keys(back)).not.toContain("daemon");
		expect(Object.keys(back.harnesses[0] ?? {})).not.toContain("key");
	});

	it("toWireHarness drops only the key", () => {
		const h = toClientRoom(TEST_DAEMON, wire).harnesses[0];
		expect(h && toWireHarness(h)).toEqual(wire.harnesses[0]);
	});
});

describe("activeHarnessKeyOf", () => {
	it("keys the active harness with the room's daemon", () => {
		expect(activeHarnessKeyOf({ daemon: TEST_DAEMON, activeHarnessId: "h1" })).toBe(
			harnessKey(TEST_DAEMON, "h1"),
		);
	});

	it("is null for a room with no harnesses instead of throwing", () => {
		expect(activeHarnessKeyOf({ daemon: TEST_DAEMON, activeHarnessId: "" })).toBeNull();
	});
});

import { describe, expect, it } from "vitest";
import { asDaemonId, type HarnessKey } from "./daemonKeys.ts";
import { createHeldMirror } from "./mailHeldMirror.ts";
import { hk } from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const OTHER = asDaemonId("d-other");
const keys = (...ids: string[]) => ids.map((id) => hk(id));

const setup = () => {
	const calls: Array<[HarnessKey, boolean]> = [];
	const mirror = createHeldMirror((key, held) => calls.push([key, held]));
	return { calls, mirror };
};

describe("createHeldMirror", () => {
	it("seeds from the snapshot", () => {
		const { calls, mirror } = setup();
		mirror.snapshot(TEST_DAEMON, keys("a", "b"));
		expect(calls).toEqual([
			[hk("a"), true],
			[hk("b"), true],
		]);
	});

	it("applies events after the snapshot and skips no-ops", () => {
		const { calls, mirror } = setup();
		mirror.snapshot(TEST_DAEMON, keys("a"));
		calls.length = 0;
		mirror.event({ key: hk("a"), held: true });
		mirror.event({ key: hk("b"), held: true });
		mirror.event({ key: hk("a"), held: false });
		expect(calls).toEqual([
			[hk("b"), true],
			[hk("a"), false],
		]);
	});

	it("buffers events that arrive before the snapshot and replays them on top of it", () => {
		const { calls, mirror } = setup();
		mirror.event({ key: hk("a"), held: false });
		mirror.event({ key: hk("c"), held: true });
		expect(calls).toEqual([]);
		mirror.snapshot(TEST_DAEMON, keys("a", "b"));
		expect(mirror.heldKeys().sort()).toEqual(keys("b", "c"));
	});

	it("a later snapshot releases what it no longer lists", () => {
		const { calls, mirror } = setup();
		mirror.snapshot(TEST_DAEMON, keys("a", "b"));
		calls.length = 0;
		mirror.snapshot(TEST_DAEMON, keys("b"));
		expect(calls).toEqual([[hk("a"), false]]);
	});

	it("forget drops a harness without calling apply", () => {
		const { calls, mirror } = setup();
		mirror.snapshot(TEST_DAEMON, keys("a"));
		calls.length = 0;
		mirror.forget(hk("a"));
		expect(calls).toEqual([]);
		expect(mirror.heldKeys()).toEqual([]);
	});

	it("drops buffered events at or below the snapshot seq and replays newer ones", () => {
		const { mirror } = setup();
		mirror.event({ key: hk("a"), held: false, seq: 4 });
		mirror.event({ key: hk("b"), held: false, seq: 5 });
		mirror.event({ key: hk("c"), held: true, seq: 6 });
		mirror.snapshot(TEST_DAEMON, keys("a", "b"), 5);
		expect(mirror.heldKeys().sort()).toEqual(keys("a", "b", "c"));
	});

	it("replays an unstamped buffered event whatever the snapshot seq", () => {
		const { mirror } = setup();
		mirror.event({ key: hk("a"), held: false });
		mirror.event({ key: hk("b"), held: false, seq: 0 });
		mirror.snapshot(TEST_DAEMON, keys("a", "b"), 9);
		expect(mirror.heldKeys()).toEqual([]);
	});
});

describe("createHeldMirror with two daemons (#986)", () => {
	it("an event from B changes only B's harness of the same id", () => {
		const { mirror } = setup();
		mirror.snapshot(TEST_DAEMON, keys("a"));
		mirror.event({ key: hk("a", OTHER), held: true });
		expect(mirror.heldKeys().sort()).toEqual([hk("a"), hk("a", OTHER)].sort());
		mirror.event({ key: hk("a", OTHER), held: false });
		expect(mirror.heldKeys()).toEqual([hk("a")]);
	});

	it("A's snapshot seq does not drop B's buffered event", () => {
		const { mirror } = setup();
		// B's counter is unrelated to A's: seq 3 on B is not "covered" by A's snapshot at 5.
		mirror.event({ key: hk("x", OTHER), held: true, seq: 3 });
		mirror.event({ key: hk("y"), held: true, seq: 3 });
		mirror.snapshot(TEST_DAEMON, [], 5);
		expect(mirror.heldKeys()).toEqual([hk("x", OTHER)]);
	});

	it("A's snapshot neither seeds nor prunes B's harnesses", () => {
		const { mirror } = setup();
		mirror.snapshot(TEST_DAEMON, keys("a"));
		mirror.event({ key: hk("a", OTHER), held: true });
		mirror.snapshot(TEST_DAEMON, []);
		expect(mirror.heldKeys()).toEqual([hk("a", OTHER)]);
	});
});

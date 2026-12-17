import { describe, expect, it, vi } from "vitest";
import { asDaemonId, type DaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import {
	cycleTarget,
	REQUESTED_EXPIRY_MS,
	RequestedActiveHarness,
	recheckDelay,
	scheduleRecheck,
	shouldClearDisplayedBadge,
	shouldClearOnRecheck,
} from "./requestedActiveHarness.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const R = (id: string, d: DaemonId = TEST_DAEMON) => roomKey(d, id);
const H = (id: string, d: DaemonId = TEST_DAEMON) => harnessKey(d, id);

const room = (active: string, daemon: DaemonId = TEST_DAEMON) => ({
	key: R("r1", daemon),
	daemon,
	activeHarnessId: active,
	harnesses: [{ key: H("a", daemon) }, { key: H("b", daemon) }, { key: H("c", daemon) }],
});

describe("RequestedActiveHarness", () => {
	it("returns the requested id while pending, else the state", () => {
		const m = new RequestedActiveHarness();
		expect(m.effectiveActive(room("a"), 0)).toBe(H("a"));
		m.note(R("r1"), H("b"), 0);
		expect(m.effectiveActive(room("a"), 100)).toBe(H("b"));
		expect(m.pending(room("a"), 100)).toBe(H("b"));
	});

	it("ends when the state shows the requested id", () => {
		const m = new RequestedActiveHarness();
		m.note(R("r1"), H("b"), 0);
		expect(m.effectiveActive(room("b"), 10)).toBe(H("b"));
		// Another client moves it on: the old request is gone, not revived.
		expect(m.effectiveActive(room("c"), 20)).toBe(H("c"));
	});

	it("expires after 3 s", () => {
		const m = new RequestedActiveHarness();
		m.note(R("r1"), H("b"), 0);
		expect(m.effectiveActive(room("a"), REQUESTED_EXPIRY_MS - 1)).toBe(H("b"));
		expect(m.effectiveActive(room("a"), REQUESTED_EXPIRY_MS)).toBe(H("a"));
	});

	it("clear ends it, and an older refusal does not end a newer request", () => {
		const m = new RequestedActiveHarness();
		m.note(R("r1"), H("b"), 0);
		m.clear(R("r1"));
		expect(m.pending(room("a"), 1)).toBeNull();
		m.note(R("r1"), H("b"), 0);
		m.note(R("r1"), H("c"), 1);
		m.clear(R("r1"), H("b"));
		expect(m.pending(room("a"), 2)).toBe(H("c"));
	});
});

describe("two daemons (#986)", () => {
	it("keeps separate entries for the same room id on two daemons", () => {
		const b = asDaemonId("d-b");
		const m = new RequestedActiveHarness();
		m.note(R("r1"), H("b"), 0);
		m.note(R("r1", b), H("c", b), 0);
		expect(m.pending(room("a"), 1)).toBe(H("b"));
		expect(m.pending(room("a", b), 1)).toBe(H("c", b));
		m.clear(R("r1", b));
		expect(m.pending(room("a", b), 2)).toBeNull();
		expect(m.pending(room("a"), 2)).toBe(H("b"));
	});

	it("the state check reads the room's own daemon", () => {
		const b = asDaemonId("d-b");
		const m = new RequestedActiveHarness();
		m.note(R("r1", b), H("b", b), 0);
		// The local room's active "b" is not daemon B's request being met.
		expect(m.pending(room("b"), 1)).toBeNull();
		expect(m.pending(room("a", b), 1)).toBe(H("b", b));
		expect(m.pending(room("b", b), 2)).toBeNull();
	});
});

describe("cycleTarget", () => {
	it("two fast steps advance twice before the state follows", () => {
		const m = new RequestedActiveHarness();
		const first = cycleTarget(m, room("a"), 1, 0);
		expect(first).toBe(H("b"));
		m.note(R("r1"), H("b"), 0);
		const second = cycleTarget(m, room("a"), 1, 5);
		expect(second).toBe(H("c"));
	});

	it("wraps backwards and treats an unknown active as the first", () => {
		const m = new RequestedActiveHarness();
		expect(cycleTarget(m, room("a"), -1, 0)).toBe(H("c"));
		expect(cycleTarget(m, room("zz"), 1, 0)).toBe(H("b"));
	});
});

describe("shouldClearDisplayedBadge", () => {
	it("holds while a different harness is pending", () => {
		expect(shouldClearDisplayedBadge(H("b"), H("a"))).toBe(false);
	});
	it("clears with nothing pending, or when the pending one is the displayed one", () => {
		expect(shouldClearDisplayedBadge(null, H("a"))).toBe(true);
		expect(shouldClearDisplayedBadge(H("a"), H("a"))).toBe(true);
	});
	it("clears again after a refusal ends the request", () => {
		const m = new RequestedActiveHarness();
		m.note(R("r1"), H("gone"), 0);
		expect(shouldClearDisplayedBadge(m.pending(room("a"), 1), H("a"))).toBe(false);
		m.clear(R("r1"), H("gone"));
		expect(shouldClearDisplayedBadge(m.pending(room("a"), 2), H("a"))).toBe(true);
	});
});

describe("expiry re-check", () => {
	it("expiresIn counts down and is null with nothing pending", () => {
		const m = new RequestedActiveHarness();
		expect(m.expiresIn(room("a"), 0)).toBeNull();
		m.note(R("r1"), H("b"), 1000);
		expect(m.expiresIn(room("a"), 1500)).toBe(REQUESTED_EXPIRY_MS - 500);
		expect(m.expiresIn(room("a"), 1000 + REQUESTED_EXPIRY_MS)).toBeNull();
	});

	it("recheckDelay is the expiry only when the clear was skipped", () => {
		expect(recheckDelay(H("b"), H("a"), 1200)).toBe(1200);
		expect(recheckDelay(H("a"), H("a"), 1200)).toBeNull();
		expect(recheckDelay(null, H("a"), null)).toBeNull();
	});

	it("shouldClearOnRecheck needs the room still active and no other pending", () => {
		expect(shouldClearOnRecheck(true, null, H("a"))).toBe(true);
		expect(shouldClearOnRecheck(true, H("a"), H("a"))).toBe(true);
		expect(shouldClearOnRecheck(true, H("b"), H("a"))).toBe(false);
		expect(shouldClearOnRecheck(false, null, H("a"))).toBe(false);
	});

	it("scheduleRecheck fires once at the delay and can be cancelled", () => {
		vi.useFakeTimers();
		try {
			const fn = vi.fn();
			scheduleRecheck(500, fn);
			vi.advanceTimersByTime(499);
			expect(fn).not.toHaveBeenCalled();
			vi.advanceTimersByTime(1);
			expect(fn).toHaveBeenCalledOnce();
			const gone = vi.fn();
			scheduleRecheck(500, gone)();
			scheduleRecheck(null, gone)();
			vi.advanceTimersByTime(1000);
			expect(gone).not.toHaveBeenCalled();
		} finally {
			vi.useRealTimers();
		}
	});
});

describe("a room with no harnesses (activeHarnessId is empty)", () => {
	const empty = { ...room(""), harnesses: [] };

	it("never throws: nothing pending, no effective active", () => {
		const m = new RequestedActiveHarness();
		expect(m.pending(empty, 0)).toBeNull();
		expect(m.expiresIn(empty, 0)).toBeNull();
		expect(m.effectiveActive(empty, 0)).toBeNull();
		expect(cycleTarget(m, empty, 1, 0)).toBeNull();
	});

	it("a request still pends over the empty state and then expires", () => {
		const m = new RequestedActiveHarness();
		m.note(R("r1"), H("a"), 0);
		expect(m.effectiveActive(empty, 1)).toBe(H("a"));
		expect(m.effectiveActive(empty, REQUESTED_EXPIRY_MS)).toBeNull();
	});

	it("cycling from an empty active with harnesses present starts at the first", () => {
		const m = new RequestedActiveHarness();
		expect(cycleTarget(m, room(""), 1, 0)).toBe(H("b"));
	});
});

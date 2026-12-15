import { describe, expect, it, vi } from "vitest";
import {
	cycleTarget,
	REQUESTED_EXPIRY_MS,
	RequestedActiveHarness,
	recheckDelay,
	scheduleRecheck,
	shouldClearDisplayedBadge,
	shouldClearOnRecheck,
} from "./requestedActiveHarness.ts";

const room = (active: string) => ({
	id: "r1",
	activeHarnessId: active,
	harnesses: [{ id: "a" }, { id: "b" }, { id: "c" }],
});

describe("RequestedActiveHarness", () => {
	it("returns the requested id while pending, else the state", () => {
		const m = new RequestedActiveHarness();
		expect(m.effectiveActive(room("a"), 0)).toBe("a");
		m.note("r1", "b", 0);
		expect(m.effectiveActive(room("a"), 100)).toBe("b");
		expect(m.pending(room("a"), 100)).toBe("b");
	});

	it("ends when the state shows the requested id", () => {
		const m = new RequestedActiveHarness();
		m.note("r1", "b", 0);
		expect(m.effectiveActive(room("b"), 10)).toBe("b");
		// Another client moves it on: the old request is gone, not revived.
		expect(m.effectiveActive(room("c"), 20)).toBe("c");
	});

	it("expires after 3 s", () => {
		const m = new RequestedActiveHarness();
		m.note("r1", "b", 0);
		expect(m.effectiveActive(room("a"), REQUESTED_EXPIRY_MS - 1)).toBe("b");
		expect(m.effectiveActive(room("a"), REQUESTED_EXPIRY_MS)).toBe("a");
	});

	it("clear ends it, and an older refusal does not end a newer request", () => {
		const m = new RequestedActiveHarness();
		m.note("r1", "b", 0);
		m.clear("r1");
		expect(m.pending(room("a"), 1)).toBeNull();
		m.note("r1", "b", 0);
		m.note("r1", "c", 1);
		m.clear("r1", "b");
		expect(m.pending(room("a"), 2)).toBe("c");
	});
});

describe("cycleTarget", () => {
	it("two fast steps advance twice before the state follows", () => {
		const m = new RequestedActiveHarness();
		const first = cycleTarget(m, room("a"), 1, 0);
		expect(first).toBe("b");
		m.note("r1", "b", 0);
		const second = cycleTarget(m, room("a"), 1, 5);
		expect(second).toBe("c");
	});

	it("wraps backwards and treats an unknown active as the first", () => {
		const m = new RequestedActiveHarness();
		expect(cycleTarget(m, room("a"), -1, 0)).toBe("c");
		expect(cycleTarget(m, room("zz"), 1, 0)).toBe("b");
	});
});

describe("shouldClearDisplayedBadge", () => {
	it("holds while a different harness is pending", () => {
		expect(shouldClearDisplayedBadge("b", "a")).toBe(false);
	});
	it("clears with nothing pending, or when the pending one is the displayed one", () => {
		expect(shouldClearDisplayedBadge(null, "a")).toBe(true);
		expect(shouldClearDisplayedBadge("a", "a")).toBe(true);
	});
	it("clears again after a refusal ends the request", () => {
		const m = new RequestedActiveHarness();
		m.note("r1", "gone", 0);
		expect(shouldClearDisplayedBadge(m.pending(room("a"), 1), "a")).toBe(false);
		m.clear("r1", "gone");
		expect(shouldClearDisplayedBadge(m.pending(room("a"), 2), "a")).toBe(true);
	});
});

describe("expiry re-check", () => {
	it("expiresIn counts down and is null with nothing pending", () => {
		const m = new RequestedActiveHarness();
		expect(m.expiresIn(room("a"), 0)).toBeNull();
		m.note("r1", "b", 1000);
		expect(m.expiresIn(room("a"), 1500)).toBe(REQUESTED_EXPIRY_MS - 500);
		expect(m.expiresIn(room("a"), 1000 + REQUESTED_EXPIRY_MS)).toBeNull();
	});

	it("recheckDelay is the expiry only when the clear was skipped", () => {
		expect(recheckDelay("b", "a", 1200)).toBe(1200);
		expect(recheckDelay("a", "a", 1200)).toBeNull();
		expect(recheckDelay(null, "a", null)).toBeNull();
	});

	it("shouldClearOnRecheck needs the room still active and no other pending", () => {
		expect(shouldClearOnRecheck(true, null, "a")).toBe(true);
		expect(shouldClearOnRecheck(true, "a", "a")).toBe(true);
		expect(shouldClearOnRecheck(true, "b", "a")).toBe(false);
		expect(shouldClearOnRecheck(false, null, "a")).toBe(false);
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

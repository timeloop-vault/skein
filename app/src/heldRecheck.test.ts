import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { HarnessKey } from "./daemonKeys.ts";
import { createHeldRecheck, HELD_RECHECK_MS } from "./heldRecheck.ts";
import { hk } from "./phaseTestSupport.ts";

describe("createHeldRecheck", () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});
	afterEach(() => {
		vi.useRealTimers();
	});

	function setup(registered = true) {
		const checks: HarnessKey[] = [];
		const state = { registered };
		const r = createHeldRecheck({
			check: (id) => checks.push(id),
			isRegistered: () => state.registered,
		});
		return { r, checks, state };
	}

	it("checks at once when the hold starts, then every 2 s", () => {
		const { r, checks } = setup();
		r.setHeld(hk("h"), true);
		expect(checks).toEqual([hk("h")]);
		vi.advanceTimersByTime(HELD_RECHECK_MS * 3);
		expect(checks).toEqual([hk("h"), hk("h"), hk("h"), hk("h")]);
	});

	it("does not start a second timer for a repeated held=true", () => {
		const { r, checks } = setup();
		r.setHeld(hk("h"), true);
		r.setHeld(hk("h"), true);
		vi.advanceTimersByTime(HELD_RECHECK_MS);
		expect(checks).toHaveLength(2);
	});

	it("stops when the hold ends", () => {
		const { r, checks } = setup();
		r.setHeld(hk("h"), true);
		r.setHeld(hk("h"), false);
		vi.advanceTimersByTime(HELD_RECHECK_MS * 3);
		expect(checks).toEqual([hk("h")]);
		expect(r.active()).toEqual([]);
	});

	it("stops, without a check, once the harness unregisters", () => {
		const { r, checks, state } = setup();
		r.setHeld(hk("h"), true);
		state.registered = false;
		vi.advanceTimersByTime(HELD_RECHECK_MS * 3);
		expect(checks).toEqual([hk("h")]);
		expect(r.active()).toEqual([]);
	});

	it("tracks harnesses independently and dispose clears every timer", () => {
		const { r, checks } = setup();
		r.setHeld(hk("a"), true);
		r.setHeld(hk("b"), true);
		r.setHeld(hk("a"), false);
		vi.advanceTimersByTime(HELD_RECHECK_MS);
		expect(checks).toEqual([hk("a"), hk("b"), hk("b")]);
		r.dispose();
		vi.advanceTimersByTime(HELD_RECHECK_MS * 3);
		expect(checks).toHaveLength(3);
		expect(vi.getTimerCount()).toBe(0);
	});
});

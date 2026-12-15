import { describe, expect, it } from "vitest";
import {
	IDLE,
	menuAlign,
	moveIndex,
	type PickState,
	pickDone,
	pickFailed,
	reconcile,
	shouldRequest,
	startPick,
} from "./pickState.ts";

describe("pickState", () => {
	it("requests only for a different value", () => {
		expect(shouldRequest("a", "a")).toBe(false);
		expect(shouldRequest("a", "b")).toBe(true);
	});

	it("walks idle -> pending -> idle on success", () => {
		const p = startPick("b");
		expect(p).toEqual({ kind: "pending", value: "b" });
		expect(pickDone(p, "b")).toEqual(IDLE);
	});

	it("walks pending -> error on failure and keeps the value it failed at", () => {
		const p = pickFailed(startPick("b"), "b", "a", "refused");
		expect(p).toEqual({ kind: "error", message: "refused", at: "a" });
	});

	it("ignores a late answer for an older pick", () => {
		const p = startPick("c");
		expect(pickDone(p, "b")).toBe(p);
		expect(pickFailed(p, "b", "a", "x")).toBe(p);
		expect(pickDone(IDLE, "b")).toBe(IDLE);
	});

	it.each<[PickState, string | null, PickState["kind"]]>([
		[{ kind: "error", message: "m", at: "a" }, "a", "error"],
		[{ kind: "error", message: "m", at: "a" }, "b", "idle"],
		[{ kind: "error", message: "m", at: "a" }, null, "idle"],
		[{ kind: "pending", value: "b" }, "x", "pending"],
		[IDLE, "a", "idle"],
	])("reconcile %j at %s -> %s", (state, current, kind) => {
		expect(reconcile(state, current).kind).toBe(kind);
	});
});

describe("moveIndex", () => {
	it.each([
		[0, 1, 3, 1],
		[2, 1, 3, 0],
		[0, -1, 3, 2],
		[1, -1, 3, 0],
		[-1, 1, 3, 0],
		[-1, -1, 3, 2],
		[0, 1, 0, -1],
		[0, 1, 1, 0],
	] as const)("from %i by %i of %i -> %i", (i, d, n, want) => {
		expect(moveIndex(i, d, n)).toBe(want);
	});
});

describe("menuAlign", () => {
	const bar = { left: 0, right: 640 };
	it("aligns left when the menu fits to the right", () => {
		expect(menuAlign({ left: 100, right: 160 }, bar, 300)).toBe("left");
	});
	it("aligns right near the right edge", () => {
		expect(menuAlign({ left: 480, right: 540 }, bar, 300)).toBe("right");
	});
	it("picks the side that overflows less when neither fits", () => {
		const narrow = { left: 0, right: 250 };
		expect(menuAlign({ left: 150, right: 200 }, narrow, 300)).toBe("right");
		expect(menuAlign({ left: 20, right: 70 }, narrow, 300)).toBe("left");
	});
});

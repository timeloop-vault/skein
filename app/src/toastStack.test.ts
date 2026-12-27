import { describe, expect, it } from "vitest";
import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { TEST_DAEMON } from "./testDaemon.ts";
import {
	appendToast,
	coalesceToast,
	findErrorToast,
	type NewToast,
	type ToastEntry,
	toastBodyClickable,
	toastRemainingMs,
} from "./toastStack.ts";

const A = TEST_DAEMON;
const B = asDaemonId("d-other");

function newToast(id: string, opts: Partial<NewToast> = {}): NewToast {
	return {
		id,
		room: roomKey(A, "r1"),
		harness: harnessKey(A, "h1"),
		kind: "claude",
		roomName: "room",
		harnessName: "harness",
		state: "waiting",
		...opts,
	};
}

describe("appendToast", () => {
	it("stamps expiresAt from now + TOAST_DISMISS_MS", () => {
		const now = 1_000;
		const next = appendToast([], newToast("a"), now);
		expect(next).toHaveLength(1);
		expect(next[0]?.expiresAt).toBe(now + 6_000);
	});

	it("caps the stack at TOAST_MAX_VISIBLE, dropping the oldest", () => {
		let stack: ToastEntry[] = [];
		for (let i = 0; i < 7; i++) {
			stack = appendToast(stack, newToast(`t${i}`), 1_000);
		}
		expect(stack).toHaveLength(5);
		expect(stack.map((t) => t.id)).toEqual(["t2", "t3", "t4", "t5", "t6"]);
	});

	it("does not touch an existing entry's expiresAt when a later toast is appended", () => {
		const first = appendToast([], newToast("a"), 1_000);
		const second = appendToast(first, newToast("b"), 5_000);
		expect(second[0]?.id).toBe("a");
		expect(second[0]?.expiresAt).toBe(first[0]?.expiresAt);
		expect(second[0]?.expiresAt).toBe(1_000 + 6_000);
	});
});

describe("coalesceToast", () => {
	it("keeps id and expiresAt while updating the patched fields", () => {
		const stack = appendToast([], newToast("a", { state: "error", detail: "first" }), 1_000);
		const next = coalesceToast(stack, 0, { detail: "second" });
		expect(next[0]?.id).toBe("a");
		expect(next[0]?.expiresAt).toBe(stack[0]?.expiresAt);
		expect(next[0]?.detail).toBe("second");
	});

	it("returns the same array when the index is out of range", () => {
		const stack = appendToast([], newToast("a"), 1_000);
		expect(coalesceToast(stack, 5, { detail: "x" })).toBe(stack);
	});
});

describe("findErrorToast", () => {
	const errorOn = (id: string, daemon: typeof A) =>
		newToast(id, {
			state: "error",
			room: roomKey(daemon, "r1"),
			harness: harnessKey(daemon, "h1"),
		});

	it("finds the live error toast of the same harness on the same daemon", () => {
		let stack: ToastEntry[] = [];
		stack = appendToast(stack, errorOn("a", A), 1_000);
		expect(findErrorToast(stack, harnessKey(A, "h1"))).toBe(0);
	});

	it("does not merge two daemons' toasts for the same room and harness ids", () => {
		let stack: ToastEntry[] = [];
		stack = appendToast(stack, errorOn("a", A), 1_000);
		expect(findErrorToast(stack, harnessKey(B, "h1"))).toBe(-1);
		stack = appendToast(stack, errorOn("b", B), 1_000);
		expect(findErrorToast(stack, harnessKey(B, "h1"))).toBe(1);
		expect(findErrorToast(stack, harnessKey(A, "h1"))).toBe(0);
	});

	it("ignores non-error toasts", () => {
		const stack = appendToast([], newToast("a"), 1_000);
		expect(findErrorToast(stack, harnessKey(A, "h1"))).toBe(-1);
	});
});

describe("toastRemainingMs", () => {
	it("returns the difference when expiry is in the future", () => {
		expect(toastRemainingMs(5_000, 1_000)).toBe(4_000);
	});

	it("clamps at 0 when expiry has already passed", () => {
		expect(toastRemainingMs(1_000, 5_000)).toBe(0);
	});

	it("clamps at 0 when expiry equals now", () => {
		expect(toastRemainingMs(1_000, 1_000)).toBe(0);
	});
});

describe("sticky toasts (#1110)", () => {
	const sticky = (id: string, key = id) => newToast(id, { stickyKey: key });
	const add = (stack: ToastEntry[], ...entries: NewToast[]) =>
		entries.reduce((s, e) => appendToast(s, e, 1_000), stack);
	const ids = (stack: ToastEntry[]) => stack.map((t) => t.id);

	it("has no expiry", () => {
		expect(add([], sticky("s"))[0]?.expiresAt).toBeNull();
	});

	it("is never pushed out, and does not count towards the cap", () => {
		let stack = add([], sticky("s1"), sticky("s2"));
		for (let i = 0; i < 7; i++) stack = add(stack, newToast(`t${i}`));
		expect(ids(stack)).toEqual(["s1", "s2", "t2", "t3", "t4", "t5", "t6"]);
	});

	it("drops no other toast when it arrives at a full stack", () => {
		let stack: ToastEntry[] = [];
		for (let i = 0; i < 5; i++) stack = add(stack, newToast(`t${i}`));
		expect(ids(add(stack, sticky("s")))).toEqual(["t0", "t1", "t2", "t3", "t4", "s"]);
	});

	it("replaces the one with the same key only", () => {
		const stack = add([], sticky("a", "k"), sticky("b", "other"), sticky("c", "k"));
		expect(ids(stack)).toEqual(["b", "c"]);
	});

	it("does not close by a click on its body, unlike an ordinary one", () => {
		expect(toastBodyClickable(sticky("s"))).toBe(false);
		expect(toastBodyClickable(newToast("t"))).toBe(true);
	});

	it("stays unexpired through a coalesce", () => {
		const next = coalesceToast(add([], sticky("s")), 0, { detail: "x" });
		expect(next[0]?.expiresAt).toBeNull();
	});
});

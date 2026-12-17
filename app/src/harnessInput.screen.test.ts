import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import type { HarnessKey } from "./daemonKeys.ts";
import { type HarnessInputTarget, harnessInput, SCREEN_SETTLE_MS } from "./harnessInputRegistry.ts";
import { hk } from "./phaseTestSupport.ts";
import type { ScreenCell, ScreenSnapshot } from "./promptScreen.ts";

// #413 — the screen check that releases an `unknown` composer latch.
beforeAll(() => {
	vi.useFakeTimers();
});
afterAll(() => {
	vi.useRealTimers();
});

const nextId = (() => {
	let n = 0;
	return () => hk(`scr_${++n}`);
})();

const COLS = 20;
const rowOf = (text: string): ScreenCell[] =>
	Array.from({ length: COLS }, (_, x) => ({ ch: [...text][x] ?? " ", dim: false }));
const RULE = "─".repeat(COLS);

/// A Claude composer between two rules; the input row is row 1.
const claudeScreen = (input: string, cursorX: number): ScreenSnapshot => ({
	rows: [rowOf(RULE), rowOf(input), rowOf(RULE)],
	cursorX,
	cursorY: 1,
});
const EMPTY = claudeScreen("❯ ", 2);
const TEXT = claudeScreen("❯ hi", 4);

const setup = (screen?: () => ScreenSnapshot | null) => {
	const id = nextId();
	const target: HarnessInputTarget = {
		paste: vi.fn(),
		bracketedPaste: () => false,
		kind: "claude",
		...(screen ? { screen } : {}),
	};
	harnessInput.register(id, target);
	return { id, target };
};
const key = (id: HarnessKey, k: string) => harnessInput.noteDraftEvent(id, { type: "key", key: k });
/// Type "a", then a cursor move: the draft is `unknown`.
const makeUnknown = (id: HarnessKey) => {
	key(id, "a");
	key(id, "\x1b[D");
	expect(harnessInput.draft(id).kind).toBe("unknown");
};

describe("harnessInput.checkScreen", () => {
	it("releases unknown to clean after the settle window and notifies the facts subscribers", () => {
		const { id } = setup(() => EMPTY);
		const cleared = vi.fn();
		const unsub = harnessInput.subscribeFacts(cleared);
		makeUnknown(id);
		vi.advanceTimersByTime(SCREEN_SETTLE_MS - 1);
		expect(harnessInput.checkScreen(id)).toBe(false);
		expect(harnessInput.draft(id).kind).toBe("unknown");
		vi.advanceTimersByTime(1);
		// The debounced timer fires at the boundary.
		expect(harnessInput.draft(id).kind).toBe("clean");
		expect(cleared).toHaveBeenCalledWith(id);
		expect(harnessInput.draftCause(id)).toBeNull();
		unsub();
	});

	it("stays unknown within the settle window", () => {
		const { id } = setup(() => EMPTY);
		makeUnknown(id);
		vi.advanceTimersByTime(SCREEN_SETTLE_MS - 10);
		expect(harnessInput.checkScreen(id)).toBe(false);
		expect(harnessInput.draft(id).kind).toBe("unknown");
	});

	it.each<[string, () => ScreenSnapshot | null]>([
		["text", () => TEXT],
		["an unrecognised layout", () => claudeScreen("no composer here", 3)],
		["a null snapshot", () => null],
		[
			"a throwing snapshot",
			() => {
				throw new Error("boom");
			},
		],
	])("stays unknown when the screen gives %s", (_n, screen) => {
		const { id } = setup(screen);
		makeUnknown(id);
		vi.advanceTimersByTime(SCREEN_SETTLE_MS + 100);
		expect(harnessInput.checkScreen(id)).toBe(false);
		expect(harnessInput.draft(id).kind).toBe("unknown");
	});

	it("does nothing without a screen reader", () => {
		const { id } = setup();
		makeUnknown(id);
		vi.advanceTimersByTime(SCREEN_SETTLE_MS + 100);
		expect(harnessInput.checkScreen(id)).toBe(false);
		expect(harnessInput.draft(id).kind).toBe("unknown");
	});

	it("never overrides typed", () => {
		const { id } = setup(() => EMPTY);
		key(id, "a");
		vi.advanceTimersByTime(SCREEN_SETTLE_MS + 100);
		expect(harnessInput.checkScreen(id)).toBe(false);
		expect(harnessInput.draft(id)).toEqual({ kind: "typed", chars: 1 });
	});

	it("debounces: one check after the LAST user event", () => {
		const screen = vi.fn(() => EMPTY);
		const { id } = setup(screen);
		makeUnknown(id);
		vi.advanceTimersByTime(SCREEN_SETTLE_MS - 100);
		key(id, "\x1b[C"); // resets the timer
		vi.advanceTimersByTime(SCREEN_SETTLE_MS - 100);
		expect(screen).not.toHaveBeenCalled();
		vi.advanceTimersByTime(100);
		expect(screen).toHaveBeenCalledTimes(1);
		expect(harnessInput.draft(id).kind).toBe("clean");
		vi.advanceTimersByTime(SCREEN_SETTLE_MS * 3);
		expect(screen).toHaveBeenCalledTimes(1);
	});

	it("does not treat a seam paste's unknown as the user's", () => {
		const screen = vi.fn(() => EMPTY);
		const { id } = setup(screen);
		// The seam's own term.paste echoes through onData as a userPaste first.
		harnessInput.noteDraftEvent(id, { type: "userPaste" });
		harnessInput.noteDraftEvent(id, { type: "seamPaste" });
		vi.advanceTimersByTime(SCREEN_SETTLE_MS * 3);
		expect(harnessInput.checkScreen(id)).toBe(false);
		expect(screen).not.toHaveBeenCalled();
		expect(harnessInput.draft(id).kind).toBe("unknown");
	});

	it("records the cause by event class only", () => {
		const { id } = setup(() => TEXT);
		key(id, "s3cret");
		expect(harnessInput.draftCause(id)?.event).toBe("printable");
		key(id, "\x1b[A");
		expect(harnessInput.draftCause(id)?.event).toBe("historyRecall");
	});
});

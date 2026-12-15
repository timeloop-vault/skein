import { afterEach, describe, expect, it, vi } from "vitest";
import { flushRoomsBounded, registerRoomsFlusher } from "./roomsFlush.ts";

afterEach(() => {
	registerRoomsFlusher(null);
	vi.useRealTimers();
	vi.restoreAllMocks();
});

describe("flushRoomsBounded", () => {
	it("resolves with no flusher registered", async () => {
		await expect(flushRoomsBounded()).resolves.toBeUndefined();
	});

	it("calls the flusher once and waits for it", async () => {
		let done = false;
		const fn = vi.fn(async () => {
			await new Promise((r) => setTimeout(r, 10));
			done = true;
		});
		registerRoomsFlusher(fn);
		await flushRoomsBounded();
		expect(fn).toHaveBeenCalledTimes(1);
		expect(done).toBe(true);
	});

	it("does not reject when the flusher rejects", async () => {
		vi.spyOn(console, "error").mockImplementation(() => {});
		registerRoomsFlusher(() => Promise.reject(new Error("boom")));
		await expect(flushRoomsBounded()).resolves.toBeUndefined();
	});

	it("is bounded by the timeout when the flusher never settles", async () => {
		vi.useFakeTimers();
		registerRoomsFlusher(() => new Promise<void>(() => {}));
		let settled = false;
		const p = flushRoomsBounded(50).then(() => {
			settled = true;
		});
		await vi.advanceTimersByTimeAsync(49);
		expect(settled).toBe(false);
		await vi.advanceTimersByTimeAsync(1);
		await p;
		expect(settled).toBe(true);
	});

	it("registering null removes the flusher", async () => {
		const fn = vi.fn(async () => {});
		registerRoomsFlusher(fn);
		registerRoomsFlusher(null);
		await flushRoomsBounded();
		expect(fn).not.toHaveBeenCalled();
	});
});

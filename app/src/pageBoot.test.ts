import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { resetPageStreams } from "./pageBoot.ts";

afterEach(() => {
	vi.restoreAllMocks();
});

describe("resetPageStreams", () => {
	it("invokes page_streams_reset exactly once, with no arguments", async () => {
		const call = vi.fn(() => Promise.resolve(0));
		await resetPageStreams(call as never);
		expect(call).toHaveBeenCalledTimes(1);
		expect(call.mock.calls[0]).toEqual(["page_streams_reset"]);
	});

	it("does not resolve before the call settles", async () => {
		let release: (n: number) => void = () => {};
		const pending = new Promise<number>((resolve) => {
			release = resolve;
		});
		const call = vi.fn(() => pending);
		let done = false;
		const result = resetPageStreams(call as never).then(() => {
			done = true;
		});
		await Promise.resolve();
		await Promise.resolve();
		expect(done).toBe(false);
		release(2);
		await result;
		expect(done).toBe(true);
	});

	it("resolves and warns once when the call rejects", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const call = vi.fn(() => Promise.reject(new Error("boom")));
		await expect(resetPageStreams(call as never)).resolves.toBeUndefined();
		expect(warn).toHaveBeenCalledTimes(1);
	});
});

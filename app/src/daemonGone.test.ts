import { afterEach, describe, expect, it, vi } from "vitest";
import { isDaemonGoneError, quietWhenDaemonGone } from "./daemonGone";

afterEach(() => vi.restoreAllMocks());

describe("isDaemonGoneError", () => {
	it("matches both messages, as string or Error", () => {
		expect(isDaemonGoneError("the Skein daemon is not connected")).toBe(true);
		expect(isDaemonGoneError(new Error("unknown daemon abc"))).toBe(true);
		expect(isDaemonGoneError("something else")).toBe(false);
	});
});

describe("quietWhenDaemonGone", () => {
	it("stays quiet when the daemon is gone", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		await quietWhenDaemonGone(Promise.reject("unknown daemon x"), "t");
		expect(warn).not.toHaveBeenCalled();
	});
	it("warns for other errors and never rejects", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		await quietWhenDaemonGone(Promise.reject(new Error("boom")), "t");
		expect(warn).toHaveBeenCalledOnce();
	});
	it("resolves on success", async () => {
		await expect(quietWhenDaemonGone(Promise.resolve(1), "t")).resolves.toBeUndefined();
	});
});

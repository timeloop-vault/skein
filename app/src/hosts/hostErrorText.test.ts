import { describe, expect, it } from "vitest";
import { hostErrorText } from "./hostErrorText.ts";
import { HOST_ERROR_CODES } from "./types.ts";

describe("hostErrorText", () => {
	it.each(HOST_ERROR_CODES)("returns the message for %s", (code) => {
		expect(hostErrorText({ code, message: `msg ${code}` })).toBe(`msg ${code}`);
	});

	it("adds the wait for rate_limited", () => {
		expect(hostErrorText({ code: "rate_limited", message: "Too many", retryAfterSecs: 30 })).toBe(
			"Too many (try again in 30 s)",
		);
	});

	it("omits the wait when absent or null", () => {
		expect(hostErrorText({ code: "rate_limited", message: "Too many" })).toBe("Too many");
		expect(hostErrorText({ code: "rate_limited", message: "Too many", retryAfterSecs: null })).toBe(
			"Too many",
		);
	});

	it("ignores retryAfterSecs on other codes", () => {
		expect(hostErrorText({ code: "timeout", message: "Slow", retryAfterSecs: 5 })).toBe("Slow");
	});

	it("falls back to String for non-HostErrors", () => {
		expect(hostErrorText("boom")).toBe("boom");
		expect(hostErrorText(new Error("x"))).toBe("Error: x");
		expect(hostErrorText(null)).toBe("null");
	});
});

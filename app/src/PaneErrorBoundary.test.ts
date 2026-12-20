import { describe, expect, it } from "vitest";
import { NO_ERROR, PaneErrorBoundary, shouldReset, stateFromError } from "./PaneErrorBoundary.tsx";

describe("PaneErrorBoundary", () => {
	it("keeps an Error and wraps other throws", () => {
		const e = new Error("boom");
		expect(stateFromError(e).error).toBe(e);
		expect(stateFromError("text").error?.message).toBe("text");
		expect(PaneErrorBoundary.getDerivedStateFromError(e).error).toBe(e);
	});

	it("starts without an error", () => {
		expect(NO_ERROR.error).toBeNull();
	});

	it("resets only when the key changes", () => {
		expect(shouldReset("a", "a")).toBe(false);
		expect(shouldReset("a", "b")).toBe(true);
		expect(shouldReset(undefined, undefined)).toBe(false);
	});
});

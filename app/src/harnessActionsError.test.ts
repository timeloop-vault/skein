import { describe, expect, it } from "vitest";
import { asDaemonId, harnessKey } from "./daemonKeys.ts";
import { type ActionsError, errorAfterResult, visibleError } from "./harnessActionsError.ts";

const a = harnessKey(asDaemonId("d"), "a");
const b = harnessKey(asDaemonId("d"), "b");
const aError: ActionsError = { harness: a, reason: "not ready" };

describe("errorAfterResult", () => {
	it("stores a refusal against the harness it was sent to", () => {
		expect(errorAfterResult(undefined, a, { ok: false, reason: "not ready" })).toEqual(aError);
	});

	it("replaces another harness's message with a newer refusal", () => {
		expect(errorAfterResult(aError, b, { ok: false, reason: "busy" })).toEqual({
			harness: b,
			reason: "busy",
		});
	});

	it("clears on success for the same harness", () => {
		expect(errorAfterResult(aError, a, { ok: true })).toBeUndefined();
	});

	it("keeps another harness's message on success", () => {
		expect(errorAfterResult(aError, b, { ok: true })).toBe(aError);
	});
});

describe("visibleError", () => {
	it("shows a message only for its own harness", () => {
		expect(visibleError(aError, a, false)).toBe("not ready");
		expect(visibleError(aError, b, false)).toBeUndefined();
		expect(visibleError(aError, undefined, false)).toBeUndefined();
	});

	it("shows nothing once dismissed", () => {
		expect(visibleError(undefined, a, false)).toBeUndefined();
	});

	it("hides a message while the menu is open and shows it once closed", () => {
		expect(visibleError(aError, a, true)).toBeUndefined();
		expect(visibleError(aError, a, false)).toBe("not ready");
	});
});

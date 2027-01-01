import { describe, expect, it } from "vitest";
import { focusOnClose, nothingHasFocus } from "./useFocusRestore.ts";

const body = { tag: "body" };

describe("nothingHasFocus", () => {
	it.each([
		["no element", null, true],
		["the body", body, true],
		["another element", { tag: "input" }, false],
	])("%s", (_name, active, expected) => {
		expect(nothingHasFocus(active, body)).toBe(expected);
	});
});

describe("focusOnClose", () => {
	it("gives the terminal focus only when no modal is left", () => {
		expect(focusOnClose(false, false)).toBe("terminal");
		expect(focusOnClose(false, true)).toBe("terminal");
		expect(focusOnClose(true, true)).toBe("opener");
		expect(focusOnClose(true, false)).toBe("leave");
	});
});

import { describe, expect, it } from "vitest";
import { nothingHasFocus } from "./useFocusRestore.ts";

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

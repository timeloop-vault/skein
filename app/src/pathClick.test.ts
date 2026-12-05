import { describe, expect, it } from "vitest";
import { pathClickAction } from "./pathClick.ts";

const ev = (metaKey: boolean, ctrlKey: boolean, shiftKey: boolean) => ({
	metaKey,
	ctrlKey,
	shiftKey,
});

describe("pathClickAction", () => {
	it("mac: Cmd opens externally, Cmd+Shift opens in Files", () => {
		expect(pathClickAction(ev(true, false, false), true)).toBe("external");
		expect(pathClickAction(ev(true, false, true), true)).toBe("files");
	});
	it("mac: no modifier, Shift alone and Ctrl (with or without Shift) do nothing", () => {
		expect(pathClickAction(ev(false, false, false), true)).toBeNull();
		expect(pathClickAction(ev(false, false, true), true)).toBeNull();
		expect(pathClickAction(ev(false, true, false), true)).toBeNull();
		expect(pathClickAction(ev(false, true, true), true)).toBeNull();
	});
	it("non-mac: Ctrl opens externally, Ctrl+Shift opens in Files", () => {
		expect(pathClickAction(ev(false, true, false), false)).toBe("external");
		expect(pathClickAction(ev(false, true, true), false)).toBe("files");
	});
	it("non-mac: no modifier, Shift alone and Meta do nothing", () => {
		expect(pathClickAction(ev(false, false, false), false)).toBeNull();
		expect(pathClickAction(ev(false, false, true), false)).toBeNull();
		expect(pathClickAction(ev(true, false, false), false)).toBeNull();
		expect(pathClickAction(ev(true, false, true), false)).toBeNull();
	});
});

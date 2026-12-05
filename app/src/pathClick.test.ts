import { describe, expect, it } from "vitest";
import { inRoomTarget, pathClickAction } from "./pathClick.ts";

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

describe("inRoomTarget", () => {
	it("sends .html and .htm, any case, to design", () => {
		expect(inRoomTarget("/r/wt/index.html")).toBe("design");
		expect(inRoomTarget("/r/wt/a.HTM")).toBe("design");
		expect(inRoomTarget("C:\\r\\wt\\Page.Html")).toBe("design");
	});
	it("sends everything else to files", () => {
		expect(inRoomTarget("/r/wt/a.ts")).toBe("files");
		expect(inRoomTarget("/r/wt/foo.html.txt")).toBe("files");
		expect(inRoomTarget("/r/wt/html")).toBe("files");
		expect(inRoomTarget("/r/wt/x.html/readme")).toBe("files");
		expect(inRoomTarget("C:\\r\\x.html\\notes")).toBe("files");
		expect(inRoomTarget("/r/wt/")).toBe("files");
		expect(inRoomTarget(".html")).toBe("files");
		expect(inRoomTarget("/r/.htm")).toBe("files");
		expect(inRoomTarget("C:\\r\\.HTML")).toBe("files");
	});
});

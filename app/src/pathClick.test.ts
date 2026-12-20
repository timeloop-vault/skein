import { describe, expect, it } from "vitest";
import {
	type InRoomResult,
	inRoomTarget,
	isLocalOnlyRefusal,
	pathClickAction,
	pathClickStep,
} from "./pathClick.ts";

describe("isLocalOnlyRefusal (#991)", () => {
	it("matches a string or an Error that starts with local_only", () => {
		expect(isLocalOnlyRefusal("local_only: this path is on another host")).toBe(true);
		expect(isLocalOnlyRefusal(new Error("local_only: this path is on another host"))).toBe(true);
	});
	it("rejects anything else", () => {
		expect(isLocalOnlyRefusal("spawn failed")).toBe(false);
		expect(isLocalOnlyRefusal("x local_only")).toBe(false);
		expect(isLocalOnlyRefusal({ message: "local_only" })).toBe(false);
		expect(isLocalOnlyRefusal(null)).toBe(false);
	});
});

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

describe("pathClickStep (#991)", () => {
	const results: InRoomResult[] = ["pending", "opened", "declined"];
	it("local external click never tries the room", () => {
		expect(pathClickStep("external", false, "pending")).toBe("external");
	});
	it("local Shift click tries the room, then falls back to external", () => {
		expect(pathClickStep("files", false, "pending")).toBe("try-in-room");
		expect(pathClickStep("files", false, "opened")).toBe("done");
		expect(pathClickStep("files", false, "declined")).toBe("external");
	});
	it("remote: both chords try the room, a decline is a notice", () => {
		for (const action of ["files", "external"] as const) {
			expect(pathClickStep(action, true, "pending")).toBe("try-in-room");
			expect(pathClickStep(action, true, "opened")).toBe("done");
			expect(pathClickStep(action, true, "declined")).toBe("notice");
		}
	});
	it("remote never yields external", () => {
		for (const action of ["files", "external"] as const)
			for (const r of results) expect(pathClickStep(action, true, r)).not.toBe("external");
	});
});

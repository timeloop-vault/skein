import { describe, expect, it, vi } from "vitest";
import { type BuildPaletteItemsParams, buildPaletteItems } from "./paletteItems.ts";
import { canRedraw, redrawTerminal, registerRedrawTarget } from "./terminalRedraw.ts";
import type { Harness, Room } from "./types.ts";

function view(frames: boolean) {
	return { isFrames: () => frames, requestRedraw: vi.fn() };
}

describe("terminalRedraw registry", () => {
	it("redraws a frames-mode view and reports it", () => {
		const v = view(true);
		const off = registerRedrawTarget("h1", v);
		expect(canRedraw("h1")).toBe(true);
		expect(redrawTerminal("h1")).toBe(true);
		expect(v.requestRedraw).toHaveBeenCalledTimes(1);
		off();
		expect(canRedraw("h1")).toBe(false);
		expect(redrawTerminal("h1")).toBe(false);
	});

	it("does nothing in raw mode or for an unknown harness", () => {
		const v = view(false);
		const off = registerRedrawTarget("h2", v);
		expect(canRedraw("h2")).toBe(false);
		expect(redrawTerminal("h2")).toBe(false);
		expect(redrawTerminal("nope")).toBe(false);
		expect(v.requestRedraw).not.toHaveBeenCalled();
		off();
	});

	it("a stale unregister does not remove a newer registration", () => {
		const off1 = registerRedrawTarget("h3", view(true));
		const v2 = view(true);
		const off2 = registerRedrawTarget("h3", v2);
		off1();
		expect(canRedraw("h3")).toBe(true);
		off2();
		expect(canRedraw("h3")).toBe(false);
	});
});

describe("Redraw terminal palette item", () => {
	const harness = { id: "hp", name: "main", kind: "copilot" } as unknown as Harness;
	const room = { id: "r", name: "r", branch: "b", harnesses: [harness] } as unknown as Room;
	const items = () =>
		buildPaletteItems({
			activeRooms: [room],
			archivedRooms: [],
			room,
			activeHarness: harness,
			activeRoomId: "r",
			theme: "dark",
			envProfiles: { names: [], active: null },
		} as unknown as BuildPaletteItemsParams).filter((i) => i.id === "cmd:redraw-terminal");

	it("is absent in raw mode", () => {
		const off = registerRedrawTarget("hp", view(false));
		expect(items()).toHaveLength(0);
		off();
	});

	it("is listed in frames mode and redraws the active harness", () => {
		const v = view(true);
		const off = registerRedrawTarget("hp", v);
		const found = items();
		expect(found).toHaveLength(1);
		expect(found[0]?.label).toBe("Redraw terminal");
		found[0]?.invoke();
		expect(v.requestRedraw).toHaveBeenCalledTimes(1);
		off();
	});
});

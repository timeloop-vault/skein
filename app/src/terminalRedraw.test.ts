import { describe, expect, it, vi } from "vitest";
import { type BuildPaletteItemsParams, buildPaletteItems } from "./paletteItems.ts";
import { hk } from "./phaseTestSupport.ts";
import { canRedraw, redrawTerminal, registerRedrawTarget } from "./terminalRedraw.ts";
import type { Harness, Room } from "./types.ts";

function view(sendable = true) {
	return { canRedraw: () => sendable, requestRedraw: vi.fn(() => sendable) };
}

describe("terminalRedraw registry", () => {
	it("redraws a mounted view and reports it", () => {
		const v = view();
		const off = registerRedrawTarget(hk("h1"), v);
		expect(canRedraw(hk("h1"))).toBe(true);
		expect(redrawTerminal(hk("h1"))).toBe(true);
		expect(v.requestRedraw).toHaveBeenCalledTimes(1);
		off();
		expect(canRedraw(hk("h1"))).toBe(false);
		expect(redrawTerminal(hk("h1"))).toBe(false);
	});

	it("a registered view that cannot send reports false", () => {
		const v = view(false);
		const off = registerRedrawTarget(hk("h2"), v);
		expect(canRedraw(hk("h2"))).toBe(false);
		expect(redrawTerminal(hk("h2"))).toBe(false);
		off();
	});

	it("does nothing for an unknown harness", () => {
		expect(canRedraw(hk("nope"))).toBe(false);
		expect(redrawTerminal(hk("nope"))).toBe(false);
	});

	it("a stale unregister does not remove a newer registration", () => {
		const off1 = registerRedrawTarget(hk("h3"), view());
		const v2 = view();
		const off2 = registerRedrawTarget(hk("h3"), v2);
		off1();
		expect(canRedraw(hk("h3"))).toBe(true);
		off2();
		expect(canRedraw(hk("h3"))).toBe(false);
	});
});

describe("Redraw terminal palette item", () => {
	const harness = { id: "hp", key: hk("hp"), name: "main", kind: "copilot" } as unknown as Harness;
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

	it("is absent without a mounted terminal", () => {
		expect(items()).toHaveLength(0);
	});

	it("is absent for a mounted terminal with no PTY", () => {
		const off = registerRedrawTarget(hk("hp"), view(false));
		expect(items()).toHaveLength(0);
		off();
	});

	it("is listed for a mounted terminal and redraws the active harness", () => {
		const v = view();
		const off = registerRedrawTarget(hk("hp"), v);
		const found = items();
		expect(found).toHaveLength(1);
		expect(found[0]?.label).toBe("Redraw terminal");
		found[0]?.invoke();
		expect(v.requestRedraw).toHaveBeenCalledTimes(1);
		off();
	});
});

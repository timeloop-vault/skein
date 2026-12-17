import { describe, expect, it } from "vitest";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import {
	type DesignPaneApi,
	getDesignPane,
	paneSummaries,
	parseOpenEntryArgs,
	parsePanesArgs,
	parseSetDeviceArgs,
	parseShowElementArgs,
	parseStateArgs,
	registerDesignPane,
	showResultFromPlacement,
} from "./designControl.ts";
import type { ElementAnchor, ElementDescriptor } from "./elementAnchor.ts";
import { hk } from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const el: ElementDescriptor = {
	selector: "div > p",
	tag: "p",
	text: "hi",
	attrs: {},
	rect: { x: 1, y: 2, w: 3, h: 4 },
};
const anchor: ElementAnchor = { ...el, entry: "index.html" };

const pane = (roomId: string, ready: boolean, daemon = TEST_DAEMON): DesignPaneApi => ({
	roomId: roomKey(daemon, roomId),
	ready: () => ready,
	whenVisible: async () => true,
	captureTarget: () => ({
		visible: true,
		laidOut: true,
		rect: null,
		cssHidden: false,
		devicePixelRatio: 1,
	}),
	getState: () => ({
		entry: "index.html",
		device: null,
		ready,
		loadFailed: false,
		errors: [],
		selected: null,
		scroll: null,
	}),
	showElement: async () => ({ tier: "selector", highlighted: true, element: el }),
	invokeElement: async () => ({ tier: "selector", invoked: true, action: "tap", element: el }),
	showChanges: async () => ({ highlighted: 0, mapped: [], unmapped: [], limits: "" }),
});

describe("registry", () => {
	it("lists panes per room and disposes", () => {
		const d1 = registerDesignPane(hk("h1"), pane("r1", true));
		const d2 = registerDesignPane(hk("h2"), pane("r1", false));
		const d3 = registerDesignPane(hk("h3"), pane("r2", true));
		expect(paneSummaries(roomKey(TEST_DAEMON, "r1"))).toEqual([
			{ harnessId: hk("h1"), mounted: true, ready: true },
			{ harnessId: hk("h2"), mounted: true, ready: false },
		]);
		d1();
		expect(paneSummaries(roomKey(TEST_DAEMON, "r1")).map((p) => p.harnessId)).toEqual([hk("h2")]);
		d2();
		d3();
		expect(paneSummaries(roomKey(TEST_DAEMON, "r2"))).toEqual([]);
	});

	it("a stale disposer does not remove a newer registration", () => {
		const first = registerDesignPane(hk("h9"), pane("r9", true));
		const second = registerDesignPane(hk("h9"), pane("r9", true));
		first();
		expect(paneSummaries(roomKey(TEST_DAEMON, "r9"))).toHaveLength(1);
		second();
		expect(paneSummaries(roomKey(TEST_DAEMON, "r9"))).toHaveLength(0);
	});
});

describe("registry with two daemons (#986)", () => {
	const other = asDaemonId("d-other");

	it("the same harness id on two daemons is two panes", () => {
		const a = registerDesignPane(hk("h1"), pane("r1", true));
		const b = registerDesignPane(hk("h1", other), pane("r1", false, other));
		expect(getDesignPane(hk("h1"))?.ready()).toBe(true);
		expect(getDesignPane(hk("h1", other))?.ready()).toBe(false);
		// A room key names its daemon: one daemon's room lists only its panes.
		expect(paneSummaries(roomKey(TEST_DAEMON, "r1")).map((p) => p.harnessId)).toEqual([hk("h1")]);
		expect(paneSummaries(roomKey(other, "r1")).map((p) => p.harnessId)).toEqual([hk("h1", other)]);
		a();
		expect(getDesignPane(hk("h1", other))).toBeDefined();
		b();
	});
});

describe("parsers", () => {
	it("panes/state require ids", () => {
		expect(parsePanesArgs({ roomId: "r" }).ok).toBe(true);
		expect(parsePanesArgs({}).ok).toBe(false);
		expect(parsePanesArgs(null).ok).toBe(false);
		expect(parseStateArgs({ roomId: "r" }).ok).toBe(false);
		expect(parseStateArgs({ roomId: "r", harnessId: "h" }).ok).toBe(true);
	});
	it("open_entry needs an entry", () => {
		expect(parseOpenEntryArgs({ roomId: "r", harnessId: "h" }).ok).toBe(false);
		expect(parseOpenEntryArgs({ roomId: "r", harnessId: "h", entry: "a.html" })).toEqual({
			ok: true,
			value: { roomId: "r", harnessId: "h", entry: "a.html" },
		});
	});
	it("show_element accepts null for the absent one and needs one of the two", () => {
		const base = { roomId: "r", harnessId: "h" };
		expect(parseShowElementArgs({ ...base, selector: "p", anchor: null })).toEqual({
			ok: true,
			value: { ...base, selector: "p" },
		});
		const a = parseShowElementArgs({ ...base, selector: null, anchor });
		expect(a.ok && a.value.anchor).toMatchObject({
			selector: anchor.selector,
			tag: anchor.tag,
			text: anchor.text,
		});
		expect(parseShowElementArgs({ ...base, selector: null, anchor: null }).ok).toBe(false);
		expect(parseShowElementArgs({ ...base, selector: 3 }).ok).toBe(false);
		const min = parseShowElementArgs({ ...base, anchor: { selector: "x" } });
		expect(min.ok && min.value.anchor?.selector).toBe("x");
		const tagOnly = parseShowElementArgs({ ...base, anchor: { tag: "p", text: "hi" } });
		expect(tagOnly.ok && tagOnly.value.anchor?.attrs).toEqual({});
		const none = parseShowElementArgs({ ...base, anchor: { text: "hi" } });
		expect(!none.ok && none.error.startsWith("bad_arguments: ")).toBe(true);
		expect(parseShowElementArgs({ ...base, anchor: { tag: "p", attrs: { a: 1 } } }).ok).toBe(false);
	});
});

describe("showResultFromPlacement", () => {
	it("maps each state", () => {
		expect(showResultFromPlacement({ state: "anchored", at: el })).toEqual({
			tier: "anchored",
			highlighted: true,
			element: el,
		});
		expect(showResultFromPlacement({ state: "reanchored", at: el })).toEqual({
			tier: "reanchored",
			highlighted: true,
			element: el,
		});
		expect(showResultFromPlacement({ state: "stale", at: el, score: 0.6 })).toEqual({
			tier: "stale",
			highlighted: false,
			element: el,
			score: 0.6,
		});
		expect(showResultFromPlacement({ state: "lost", at: null })).toEqual({
			tier: "not_found",
			highlighted: false,
			element: null,
		});
	});
});

describe("parseSetDeviceArgs", () => {
	const base = { roomId: "r", harnessId: "h" };
	it("accepts an object or null device", () => {
		expect(parseSetDeviceArgs({ ...base, device: { preset: "none" } })).toEqual({
			ok: true,
			value: { ...base, device: { preset: "none" } },
		});
		expect(parseSetDeviceArgs({ ...base, device: null })).toEqual({
			ok: true,
			value: { ...base, device: null },
		});
	});
	it.each([
		["missing roomId", { harnessId: "h", device: null }],
		["missing harnessId", { roomId: "r", device: null }],
		["missing device", base],
		["string device", { ...base, device: "iphone-14" }],
		["array device", { ...base, device: [] }],
		["non-object args", "x"],
	])("refuses %s", (_n, args) => {
		const r = parseSetDeviceArgs(args);
		expect(r.ok).toBe(false);
		if (!r.ok) expect(r.error.startsWith("bad_arguments: ")).toBe(true);
	});
});

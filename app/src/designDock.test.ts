import { describe, expect, it } from "vitest";
import type { HarnessKey } from "./daemonKeys.ts";
import {
	dockedDesignHarnesses,
	effectiveRightPaneTab,
	shownDesignHarness,
	withDocked,
} from "./designDock.ts";
import type { Harness } from "./types.ts";

const k = (id: string) => `d/${id}` as HarnessKey;
const h = (id: string, kind: Harness["kind"]) => ({ id, key: k(id), kind, name: id }) as Harness;
const hs = [h("a", "design"), h("b", "claude"), h("c", "design"), h("d", "design")];

describe("dockedDesignHarnesses", () => {
	it.each([
		["nothing docked", {}, []],
		["only design kinds count", { [k("a")]: true, [k("b")]: true }, ["a"]],
		["room order, not dock order", { [k("d")]: true, [k("a")]: true }, ["a", "d"]],
		["unknown keys ignored", { [k("zzz")]: true }, []],
		["a bare id does not match", { a: true }, []],
	] as const)("%s", (_n, docked, ids) => {
		expect(dockedDesignHarnesses(hs, docked as never).map((x) => x.id)).toEqual(ids);
	});
});

describe("shownDesignHarness", () => {
	const list = [hs[0] as Harness, hs[2] as Harness];
	it.each([
		["pick still docked", k("c"), "c"],
		["stale pick falls to first", k("d"), "a"],
		["no pick", undefined, "a"],
	] as const)("%s", (_n, pick, id) => {
		expect(shownDesignHarness(list, pick)?.id).toBe(id);
	});
	it("undefined when none docked", () => {
		expect(shownDesignHarness([], k("a"))).toBeUndefined();
	});
});

describe("effectiveRightPaneTab", () => {
	it.each([
		["design", true, "design"],
		["design", false, "context"],
		["review", false, "review"],
		["context", true, "context"],
	] as const)("%s docked=%s -> %s", (tab, has, want) => {
		expect(effectiveRightPaneTab(tab, has)).toBe(want);
	});
});

describe("withDocked", () => {
	it("docks and undocks immutably", () => {
		const a = withDocked({}, k("a"), true);
		expect(a).toEqual({ [k("a")]: true });
		expect(withDocked(a, k("a"), false)).toEqual({});
	});
	it("returns the same object when unchanged", () => {
		const a = { [k("a")]: true } as const;
		expect(withDocked(a, k("a"), true)).toBe(a);
		const e = {};
		expect(withDocked(e, k("a"), false)).toBe(e);
	});
});

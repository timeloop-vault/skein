import { describe, expect, it } from "vitest";
import {
	addCustomNudge,
	CUSTOM_NUDGE_ID_PREFIX,
	type CustomNudge,
	customNudgeDefs,
	moveCustomNudge,
	parseCustomNudges,
	removeCustomNudge,
	serializeCustomNudges,
	updateCustomNudge,
} from "./customNudges.ts";

const n = (id: string, label = `L${id}`, body = `B${id}`): CustomNudge => ({ id, label, body });

describe("parseCustomNudges", () => {
	it("returns [] for garbage", () => {
		for (const raw of [null, undefined, 3, "x", [], true, {}, { nudges: "no" }, { nudges: {} }]) {
			expect(parseCustomNudges(raw)).toEqual([]);
		}
	});

	it("reads a well-formed envelope", () => {
		expect(parseCustomNudges({ version: 1, nudges: [n("a"), n("b")] })).toEqual([n("a"), n("b")]);
	});

	it("drops bad entries", () => {
		const raw = {
			version: 1,
			nudges: [
				n("ok"),
				null,
				"s",
				{ id: "", label: "l", body: "b" },
				{ id: 1, label: "l", body: "b" },
				{ id: "x", label: 2, body: "b" },
				{ id: "y", label: "l" },
			],
		};
		expect(parseCustomNudges(raw)).toEqual([n("ok")]);
	});

	it("keeps the first of duplicate ids", () => {
		const raw = { version: 1, nudges: [n("a", "first"), n("a", "second")] };
		expect(parseCustomNudges(raw)).toEqual([n("a", "first")]);
	});

	it("ignores unknown fields and a wrong or future version", () => {
		const raw = { version: 7, extra: 1, nudges: [{ ...n("a"), more: true }] };
		expect(parseCustomNudges(raw)).toEqual([n("a")]);
		expect(parseCustomNudges({ version: "x", nudges: [n("a")] })).toEqual([n("a")]);
	});
});

describe("serializeCustomNudges", () => {
	it("round-trips through parse", () => {
		const list = [n("a"), n("b")];
		const stored = serializeCustomNudges(list);
		expect(stored.version).toBe(1);
		expect(parseCustomNudges(JSON.parse(JSON.stringify(stored)))).toEqual(list);
	});
});

describe("list operations", () => {
	it("add appends and ignores a duplicate id", () => {
		const list = [n("a")];
		expect(addCustomNudge(list, n("b"))).toEqual([n("a"), n("b")]);
		expect(addCustomNudge(list, n("a", "other"))).toBe(list);
		expect(list).toEqual([n("a")]);
	});

	it("update patches, and is a no-op for unknown id or equal values", () => {
		const list = [n("a"), n("b")];
		expect(updateCustomNudge(list, "a", { label: "X" })).toEqual([n("a", "X", "Ba"), n("b")]);
		expect(updateCustomNudge(list, "a", { body: "Y" })[0]).toEqual(n("a", "La", "Y"));
		expect(updateCustomNudge(list, "zz", { label: "X" })).toBe(list);
		expect(updateCustomNudge(list, "a", { label: "La", body: "Ba" })).toBe(list);
		expect(updateCustomNudge(list, "a", {})).toBe(list);
	});

	it("remove drops one, and is a no-op for unknown id", () => {
		const list = [n("a"), n("b")];
		expect(removeCustomNudge(list, "a")).toEqual([n("b")]);
		expect(removeCustomNudge(list, "zz")).toBe(list);
	});

	it("move swaps neighbours and is a no-op at the ends", () => {
		const list = [n("a"), n("b"), n("c")];
		expect(moveCustomNudge(list, "b", -1).map((x) => x.id)).toEqual(["b", "a", "c"]);
		expect(moveCustomNudge(list, "b", 1).map((x) => x.id)).toEqual(["a", "c", "b"]);
		expect(moveCustomNudge(list, "a", -1)).toBe(list);
		expect(moveCustomNudge(list, "c", 1)).toBe(list);
		expect(moveCustomNudge(list, "zz", 1)).toBe(list);
	});
});

describe("customNudgeDefs", () => {
	it("prefixes ids, trims the label, keeps the body verbatim", () => {
		const defs = customNudgeDefs([n("a", "  Hi  ", "  body\n")]);
		expect(defs).toHaveLength(1);
		expect(defs[0]).toMatchObject({
			id: `${CUSTOM_NUDGE_ID_PREFIX}a`,
			label: "Hi",
			defaultBody: "  body\n",
			scope: "actions",
		});
		expect(defs[0]?.description).not.toBe("");
	});

	it("skips blank labels and blank bodies", () => {
		const list = [n("a", "  ", "b"), n("b", "l", " \n"), n("c")];
		expect(customNudgeDefs(list).map((d) => d.id)).toEqual(["custom:c"]);
	});
});

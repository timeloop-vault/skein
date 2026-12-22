import { describe, expect, it } from "vitest";
import type { ContextLimitRule } from "../contextLimits.ts";
import {
	addRow,
	closeRow,
	commitRow,
	editRow,
	errorResolved,
	fieldErrors,
	fromRules,
	type LimitRow,
	type LimitsDraft,
	moveRow,
	needsWrite,
	openRow,
	removeRow,
	rulesOf,
	sameRules,
	shouldAdopt,
} from "./contextLimitsDraft.ts";

const PLAN: ContextLimitRule = { pattern: "plan*", limit: 150_000 };
const ALL: ContextLimitRule = { pattern: "*", limit: 90_500, body: "stop {agent}" };

const base = () => fromRules([PLAN, ALL]);

const row = (draft: LimitsDraft, id: number): LimitRow => {
	const found = draft.rows.find((r) => r.id === id);
	if (found === undefined) throw new Error(`no row ${id}`);
	return found;
};

describe("fromRules / rulesOf", () => {
	it("starts closed and untouched, with the limit as displayed", () => {
		const d = base();
		expect(d.openId).toBeNull();
		expect(d.rows.map((r) => r.limit)).toEqual(["150k", "90500"]);
		expect(d.rows.every((r) => !r.touched.pattern && !r.touched.limit)).toBe(true);
		expect(rulesOf(d)).toEqual([PLAN, ALL]);
	});
});

describe("editRow / commitRow", () => {
	it("keeps the old rule while a saved row is half typed", () => {
		let d = openRow(base(), 0);
		d = editRow(d, 0, { limit: "20x" });
		expect(rulesOf(d)).toEqual([PLAN, ALL]);
		d = commitRow(d, 0, "limit");
		expect(rulesOf(d)).toEqual([PLAN, ALL]);
		expect(row(d, 0).limit).toBe("20x");
	});
	it("does not change saved until committed", () => {
		const d = editRow(base(), 0, { limit: "200k" });
		expect(rulesOf(d)).toEqual([PLAN, ALL]);
		expect(rulesOf(commitRow(d, 0, "limit"))[0]).toEqual({ pattern: "plan*", limit: 200_000 });
	});
	it("leaves a new row with only a pattern out", () => {
		let d = addRow(base());
		d = commitRow(editRow(d, 2, { pattern: "build" }), 2, "pattern");
		expect(rulesOf(d)).toEqual([PLAN, ALL]);
		d = commitRow(editRow(d, 2, { limit: "10k" }), 2, "limit");
		expect(rulesOf(d)[2]).toEqual({ pattern: "build", limit: 10_000 });
	});
	it("holds both of two commits in succession", () => {
		let d = commitRow(editRow(base(), 0, { limit: "1k" }), 0);
		d = commitRow(editRow(d, 1, { limit: "2k" }), 1);
		expect(rulesOf(d).map((r) => r.limit)).toEqual([1000, 2000]);
	});
	it("returns the same draft when nothing changes", () => {
		const d = commitRow(base(), 0);
		expect(commitRow(d, 0)).toBe(d);
		expect(editRow(d, 0, { pattern: "plan*" })).toBe(d);
		expect(editRow(d, 9, { pattern: "x" })).toBe(d);
		expect(commitRow(d, 9)).toBe(d);
	});
});

describe("openRow / closeRow", () => {
	it("closes the first row when another opens", () => {
		let d = editRow(openRow(base(), 0), 0, { limit: "200000" });
		d = openRow(d, 1);
		expect(d.openId).toBe(1);
		expect(row(d, 0).limit).toBe("200k");
		expect(rulesOf(d)[0]?.limit).toBe(200_000);
		expect(openRow(d, 1)).toBe(d);
		expect(openRow(d, 9)).toBe(d);
	});
	it("restores an invalid saved row on close", () => {
		let d = editRow(openRow(base(), 0), 0, { pattern: " ", limit: "200k" });
		d = closeRow(commitRow(d, 0));
		expect(d.openId).toBeNull();
		expect(row(d, 0)).toEqual(row(base(), 0));
	});
	it("removes a never valid row on close", () => {
		const d = closeRow(editRow(addRow(base()), 2, { pattern: "x" }));
		expect(d.rows).toHaveLength(2);
		expect(d.openId).toBeNull();
		expect(closeRow(d)).toBe(d);
	});
	it("addRow closes the open row and opens the new one", () => {
		let d = addRow(base());
		d = addRow(d);
		expect(d.rows.map((r) => r.id)).toEqual([0, 1, 3]);
		expect(d.openId).toBe(3);
	});
});

describe("moveRow / removeRow", () => {
	it("keeps the new order, and the body through the move", () => {
		const d = moveRow(base(), 1, -1);
		expect(rulesOf(d)).toEqual([ALL, PLAN]);
	});
	it("omits a body that is blanked", () => {
		const d = commitRow(editRow(base(), 1, { body: "  " }), 1);
		const moved = rulesOf(moveRow(d, 1, -1))[0];
		expect(moved).toEqual({ pattern: "*", limit: 90_500 });
		expect(moved !== undefined && "body" in moved).toBe(false);
	});
	it("is a no-op at the ends", () => {
		const d = base();
		expect(moveRow(d, 0, -1)).toBe(d);
		expect(moveRow(d, 1, 1)).toBe(d);
		expect(moveRow(d, 9, 1)).toBe(d);
	});
	it("keeps an invalid open row's text while moving", () => {
		const d = moveRow(editRow(openRow(base(), 1), 1, { limit: "abc" }), 1, -1);
		expect(d.openId).toBe(1);
		expect(row(d, 1).limit).toBe("abc");
		expect(rulesOf(d)).toEqual([ALL, PLAN]);
	});
	it("removes a row, closing it if open", () => {
		const d = openRow(base(), 0);
		expect(removeRow(d, 0).openId).toBeNull();
		expect(removeRow(d, 1).openId).toBe(0);
		expect(rulesOf(removeRow(d, 0))).toEqual([ALL]);
		expect(removeRow(d, 9)).toBe(d);
	});
});

describe("fieldErrors", () => {
	it("shows errors for touched fields only", () => {
		let d = addRow(base());
		expect(fieldErrors(row(d, 2))).toEqual({ pattern: null, limit: null });
		d = commitRow(d, 2, "pattern");
		expect(fieldErrors(row(d, 2))).toEqual({ pattern: "Enter an agent pattern.", limit: null });
		d = commitRow(d, 2, "limit");
		expect(fieldErrors(row(d, 2)).limit).toBe("Enter a limit.");
		d = editRow(d, 2, { limit: "0" });
		expect(fieldErrors(row(d, 2)).limit).toMatch(/whole count/);
	});
});

describe("sameRules", () => {
	it("ignores key order and treats a missing and a null body as equal", () => {
		const nulled = { body: null, limit: 150_000, pattern: "plan*" } as unknown as ContextLimitRule;
		expect(sameRules([PLAN], [nulled])).toBe(true);
		expect(sameRules([PLAN], [{ ...PLAN, body: undefined } as unknown as ContextLimitRule])).toBe(
			true,
		);
		expect(sameRules([PLAN, ALL], [ALL, PLAN])).toBe(false);
		expect(sameRules([PLAN], [PLAN, ALL])).toBe(false);
		expect(sameRules([ALL], [{ ...ALL, body: "other" }])).toBe(false);
	});
});

describe("needsWrite", () => {
	it("compares with what was last asked for", () => {
		expect(needsWrite([PLAN], [PLAN])).toBe(false);
		expect(needsWrite([PLAN], [ALL])).toBe(true);
	});
	it("always retries after a failed write", () => {
		expect(needsWrite([], null)).toBe(true);
	});
});

describe("shouldAdopt", () => {
	it("takes stored rules that differ while idle", () => {
		expect(shouldAdopt([ALL], base(), false, false)).toBe(true);
	});
	it("keeps the draft for its own echo, and while busy or failed", () => {
		expect(shouldAdopt([PLAN, ALL], openRow(base(), 0), false, false)).toBe(false);
		expect(shouldAdopt([ALL], base(), true, false)).toBe(false);
		expect(shouldAdopt([ALL], base(), false, true)).toBe(false);
	});
});

describe("errorResolved", () => {
	it("is resolved when the stored rules are the draft's", () => {
		expect(errorResolved([PLAN, ALL], base(), false)).toBe(true);
	});
	it("is not while a write is in flight", () => {
		expect(errorResolved([PLAN, ALL], base(), true)).toBe(false);
	});
	it("is not while the stored rules differ", () => {
		expect(errorResolved([ALL], base(), false)).toBe(false);
	});
});

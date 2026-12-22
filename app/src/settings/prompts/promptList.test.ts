import { describe, expect, it } from "vitest";
import { NUDGES } from "../../nudgeRegistry.ts";
import {
	builtInTitle,
	customTitle,
	NO_OPEN_ROW,
	openAdded,
	promptPreview,
	promptRows,
	toggleRow,
} from "./promptList.ts";

describe("titles", () => {
	it("drops the Nudge prefix and capitalizes", () => {
		expect(builtInTitle("Nudge: land")).toBe("Land");
		expect(builtInTitle("Worktree sweep")).toBe("Worktree sweep");
	});

	it("names a blank custom prompt", () => {
		expect(customTitle("  ")).toBe("Untitled");
		expect(customTitle("Ask for tests")).toBe("Ask for tests");
	});
});

describe("promptPreview", () => {
	it("folds a multi-line body into one line", () => {
		expect(promptPreview("  one\n\ntwo\t three\n")).toBe("one two three");
	});

	it("says so when there is no text", () => {
		expect(promptPreview(" \n ")).toBe("No text yet");
	});

	it("bounds a long body", () => {
		expect(promptPreview("x".repeat(5000))).toHaveLength(240);
	});
});

describe("promptRows", () => {
	const custom = [
		{ id: "a", label: "First", body: "1" },
		{ id: "b", label: "", body: "" },
	];
	const rows = promptRows(NUDGES, { "review-land": "Ship it." }, custom);

	it("lists built-ins in registry order, then custom ones in stored order", () => {
		expect(rows.map((r) => r.key)).toEqual([...NUDGES.map((d) => d.id), "custom:a", "custom:b"]);
	});

	it("marks only an overridden built-in as edited and previews its override", () => {
		const builtIns = rows.flatMap((r) => (r.kind === "builtin" ? [r] : []));
		expect(builtIns.filter((r) => r.edited).map((r) => r.key)).toEqual(["review-land"]);
		expect(builtIns[0]?.preview).toBe("Ship it.");
	});

	it("flags the ends of the custom list", () => {
		const ends = rows.flatMap((r) => (r.kind === "custom" ? [[r.first, r.last]] : []));
		expect(ends).toEqual([
			[true, false],
			[false, true],
		]);
	});
});

describe("open row", () => {
	it("opens one row at a time and toggles it shut", () => {
		const a = toggleRow(NO_OPEN_ROW, "a");
		expect(a.key).toBe("a");
		expect(toggleRow(a, "b").key).toBe("b");
		expect(toggleRow(a, "a")).toEqual(NO_OPEN_ROW);
	});

	it("selects the name only for a just-added prompt", () => {
		const added = openAdded("x");
		expect(added).toEqual({ key: "custom:x", selectName: true });
		const reopened = toggleRow(toggleRow(added, "custom:x"), "custom:x");
		expect(reopened).toEqual({ key: "custom:x", selectName: false });
	});
});

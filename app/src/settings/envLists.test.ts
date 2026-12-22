import { describe, expect, it } from "vitest";
import {
	openAfterRemove,
	pathDirsToText,
	pathRows,
	profileSummary,
	textToPathDirs,
	toggleOpen,
	variableSummary,
} from "./envLists.ts";

const vars = (n: number) =>
	Array.from({ length: n }, () => ({ key: "A", value: "1", unset: false }));

describe("PATH box", () => {
	it("keeps every line while typing", () => {
		for (const text of ["", "a", "a\n", "\n", "a\n\nb", "  a  "]) {
			expect(pathDirsToText(textToPathDirs(text))).toBe(text);
		}
	});

	it("parses an empty box to no directories, and either line ending", () => {
		expect(textToPathDirs("")).toEqual([]);
		expect(textToPathDirs("a\r\nb\nc")).toEqual(["a", "b", "c"]);
	});

	it("is two to eight lines tall", () => {
		expect(pathRows([])).toBe(2);
		expect(pathRows(["a", "b", "c"])).toBe(3);
		expect(pathRows(Array.from({ length: 12 }, () => "a"))).toBe(8);
	});
});

describe("summaries", () => {
	it("counts a profile's variables and marks the active one", () => {
		const profile = (n: number) => ({ name: "work", vars: vars(n) });
		expect(profileSummary(profile(0), false)).toBe("No variables");
		expect(profileSummary(profile(1), false)).toBe("1 variable");
		expect(profileSummary(profile(3), true)).toBe("Active · 3 variables");
		expect(profileSummary(profile(0), true)).toBe("Active · no variables");
	});

	it("shows a variable's value, or that it is empty", () => {
		expect(variableSummary({ key: "A", value: "vim" })).toBe("vim");
		expect(variableSummary({ key: "A", value: "" })).toBe("(empty)");
	});
});

describe("the open entry", () => {
	it("is at most one, and toggles off", () => {
		expect(toggleOpen(null, 1)).toEqual({ index: 1, added: false });
		expect(toggleOpen({ index: 0, added: true }, 1)).toEqual({ index: 1, added: false });
		expect(toggleOpen({ index: 1, added: true }, 1)).toBeNull();
	});

	it("closes when removed and follows its row otherwise", () => {
		const open = { index: 2, added: false };
		expect(openAfterRemove(open, 2)).toBeNull();
		expect(openAfterRemove(open, 0)).toEqual({ index: 1, added: false });
		expect(openAfterRemove(open, 3)).toEqual(open);
		expect(openAfterRemove(null, 0)).toBeNull();
	});
});

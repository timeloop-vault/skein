import { describe, expect, it } from "vitest";
import { isMarkdownPath, parseMdViewMode } from "./mdModes.ts";

describe("isMarkdownPath", () => {
	it("accepts md, markdown, mdx in any case", () => {
		for (const p of ["a.md", "C:\\r\\A.MD", "/x/y.Markdown", "z.mdx", "a.b.md"]) {
			expect(isMarkdownPath(p)).toBe(true);
		}
	});
	it("rejects everything else", () => {
		for (const p of ["a.mdd", "md", "a.md.txt", "a.ts", "", "readme"]) {
			expect(isMarkdownPath(p)).toBe(false);
		}
	});
});

describe("parseMdViewMode", () => {
	it("keeps valid modes", () => {
		expect(parseMdViewMode("preview")).toBe("preview");
		expect(parseMdViewMode("split")).toBe("split");
		expect(parseMdViewMode("source")).toBe("source");
	});
	it("falls back to source", () => {
		expect(parseMdViewMode("nope")).toBe("source");
		expect(parseMdViewMode(null)).toBe("source");
		expect(parseMdViewMode(3)).toBe("source");
	});
});

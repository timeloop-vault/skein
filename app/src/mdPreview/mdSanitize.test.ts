import { describe, expect, it } from "vitest";
import { MD_PURIFY_CONFIG } from "./mdSanitize.ts";

describe("MD_PURIFY_CONFIG", () => {
	const attrs: string[] = MD_PURIFY_CONFIG.ALLOWED_ATTR;
	const tags: string[] = MD_PURIFY_CONFIG.ALLOWED_TAGS;

	it("forbids href, src, style and every on* attribute", () => {
		for (const a of ["href", "src", "srcset", "style", "xlink:href", "action"]) {
			expect(attrs).not.toContain(a);
		}
		expect(attrs.filter((a) => a.startsWith("on"))).toEqual([]);
	});
	it("allows only class/alt/... plus the data-md-* names", () => {
		for (const a of attrs) {
			expect(a).toMatch(
				/^(class|alt|title|align|start|type|checked|disabled|colspan|rowspan|data-md-[a-z]+)$/,
			);
		}
		expect(MD_PURIFY_CONFIG.ALLOW_DATA_ATTR).toBe(false);
		expect(MD_PURIFY_CONFIG.ALLOW_UNKNOWN_PROTOCOLS).toBe(false);
	});
	it("excludes every script-capable tag", () => {
		for (const t of [
			"script",
			"iframe",
			"object",
			"embed",
			"style",
			"svg",
			"math",
			"form",
			"link",
			"meta",
			"base",
			"video",
			"audio",
		]) {
			expect(tags).not.toContain(t);
		}
	});
	it("allows the tags the renderer emits", () => {
		for (const t of ["a", "img", "input", "table", "th", "td", "pre", "code", "li"]) {
			expect(tags).toContain(t);
		}
	});
});

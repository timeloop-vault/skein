import { describe, expect, it } from "vitest";
import { decideLinkAction } from "./mdActions.ts";

const CUR = "C:\\r\\docs\\a.md";

describe("decideLinkAction", () => {
	it("opens http, https and mailto", () => {
		for (const url of ["http://x.io/", "https://x.io/a?b#c", "mailto:a@b.c"]) {
			expect(decideLinkAction({ mdLink: "external", mdUrl: url }, CUR)).toEqual({
				type: "open-url",
				url,
			});
		}
	});
	it("re-checks the scheme", () => {
		for (const url of ["javascript:alert(1)", "file:///etc/passwd", "tauri://x", "", "nope"]) {
			expect(decideLinkAction({ mdLink: "external", mdUrl: url }, CUR)).toEqual({ type: "none" });
		}
		expect(decideLinkAction({ mdLink: "external" }, CUR)).toEqual({ type: "none" });
	});
	it("scrolls for anchors", () => {
		expect(decideLinkAction({ mdLink: "anchor", mdSlug: "Intro" }, CUR)).toEqual({
			type: "scroll",
			slug: "Intro",
		});
		expect(decideLinkAction({ mdLink: "anchor" }, CUR)).toEqual({ type: "none" });
	});
	it("opens another file, with an optional slug", () => {
		expect(decideLinkAction({ mdLink: "file", mdPath: "C:\\r\\b.md" }, CUR)).toEqual({
			type: "open-file",
			path: "C:\\r\\b.md",
		});
		expect(decideLinkAction({ mdLink: "file", mdPath: "C:\\r\\b.md", mdSlug: "s" }, CUR)).toEqual({
			type: "open-file",
			path: "C:\\r\\b.md",
			slug: "s",
		});
	});
	it("scrolls when the file link is the current file", () => {
		expect(
			decideLinkAction({ mdLink: "file", mdPath: "c:/R/docs/a.md", mdSlug: "s" }, CUR),
		).toEqual({ type: "scroll", slug: "s" });
		expect(decideLinkAction({ mdLink: "file", mdPath: "C:\\r\\docs\\a.md" }, CUR)).toEqual({
			type: "none",
		});
	});
	it("ignores blocked and unknown", () => {
		expect(decideLinkAction({ mdLink: "blocked" }, CUR)).toEqual({ type: "none" });
		expect(decideLinkAction({}, CUR)).toEqual({ type: "none" });
	});
});

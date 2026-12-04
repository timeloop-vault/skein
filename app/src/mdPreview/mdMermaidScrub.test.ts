import { describe, expect, it } from "vitest";
import { attrHasRemoteUrl, hrefAction, isLocalRef, scrubCss } from "./mdMermaidScrub.ts";

describe("hrefAction", () => {
	it.each([
		["a", "#x", "drop-attr"],
		["A", "https://x", "drop-attr"],
		["use", "#sym", "keep"],
		["use", "https://x/s.svg#sym", "drop-element"],
		["image", "data:image/png;base64,AA", "drop-element"],
		["image", "#x", "keep"],
		["linearGradient", "#g", "keep"],
		["linearGradient", "//x#g", "drop-attr"],
		["use", "\u0001 javascript:alert(1)", "drop-element"],
		["linearGradient", " \t\njavascript:alert(1)", "drop-attr"],
		["use", "#", "drop-element"],
		["linearGradient", "#", "drop-attr"],
	])("%s + %j -> %s", (name, value, want) => {
		expect(hrefAction(name, value)).toBe(want);
	});
});

describe("attrHasRemoteUrl", () => {
	it("flags non-fragment url() references", () => {
		for (const v of [
			"url(https://x/p.svg#a)",
			"URL( 'https://x' )",
			"url(//x)",
			"u\\72l(https://x)",
		]) {
			expect(attrHasRemoteUrl(v), v).toBe(true);
		}
	});
	it("allows same-document refs and plain values", () => {
		for (const v of ["url(#arrow)", 'url("#a")', "#fff", "none"]) {
			expect(attrHasRemoteUrl(v), v).toBe(false);
		}
	});
});

const armed = (s: string) => /url\s*\(|image-set|\bsrc\s*\(|cross-fade/i.test(s);
const fetches = (s: string) => /https?:|\/\/x|data:|@import/i.test(s);

describe("isLocalRef", () => {
	it("accepts only #fragment", () => {
		expect(isLocalRef("#a")).toBe(true);
		expect(isLocalRef("  #arrow ")).toBe(true);
		for (const v of [
			"",
			"#",
			"https://x",
			"//x",
			"data:image/png;base64,AA",
			"a#b",
			"javascript:1",
		]) {
			expect(isLocalRef(v)).toBe(false);
		}
	});
});

describe("scrubCss", () => {
	it("drops @import in every form", () => {
		expect(fetches(scrubCss("@import url(https://x);a{b:c}"))).toBe(false);
		expect(fetches(scrubCss('@import "https://x";a{b:c}'))).toBe(false);
		expect(scrubCss('@import "https://x";a{b:c}')).toContain("a{b:c}");
		expect(fetches(scrubCss("@IMPORT 'https://x'"))).toBe(false);
	});
	it("replaces remote url()", () => {
		expect(scrubCss("a{background:url(https://x/a.png)}")).toBe("a{background:none}");
		expect(fetches(scrubCss("a{b:url( 'HTTPS://x' )}"))).toBe(false);
		expect(fetches(scrubCss("a{b:url(//x)}"))).toBe(false);
		expect(fetches(scrubCss("a{b:url(data:image/png;base64,AA)}"))).toBe(false);
		expect(fetches(scrubCss("a{b:URL(https://x)}"))).toBe(false);
	});
	it("keeps same-document references", () => {
		expect(scrubCss("a{marker-end:url(#arrowhead)}")).toBe("a{marker-end:url(#arrowhead)}");
		expect(scrubCss('a{fill:url("#a")}')).toBe('a{fill:url("#a")}');
		expect(scrubCss("a{fill:url( '#a' )}")).toBe("a{fill:url( '#a' )}");
	});
	it("drops everything when an escape hides a fetch", () => {
		expect(scrubCss("a{b:u\\72l(https://x)}")).toBe("");
		expect(scrubCss("a{b:\\75rl(https://x)}")).toBe("");
		expect(scrubCss("\\@import 'https://x';")).toBe("");
	});
	it("tolerates harmless escapes and comments", () => {
		expect(scrubCss('a{content:"\\201C"}')).toBe('a{content:"\\201C"}');
		expect(fetches(scrubCss("a{b:u/**/rl(https://x)}"))).toBe(false);
		expect(fetches(scrubCss("a{b:url/*c*/(https://x)}"))).toBe(false);
	});
	it("disarms other fetching functions and unterminated url(", () => {
		expect(armed(scrubCss('a{b:image-set("https://x" 1x)}'))).toBe(false);
		expect(armed(scrubCss('a{b:-webkit-image-set("https://x" 1x)}'))).toBe(false);
		expect(armed(scrubCss("a{b:url(https://x"))).toBe(false);
		expect(armed(scrubCss("a{b:src(https://x)}"))).toBe(false);
	});
	it("leaves ordinary CSS alone", () => {
		const css = "#m1 .node rect{fill:#ececff;stroke:#9370db;stroke-width:1px}";
		expect(scrubCss(css)).toBe(css);
	});
});

// Pure string scrubbing for the Mermaid SVG sink (#861, layer two). A diagram
// must not cause a network fetch, and CSS is the way an otherwise inert SVG
// does that: `@import`, `url(https://...)`, `image-set("...")`. Everything here
// works on strings so it is testable without a DOM.
//
// CSS escapes: `u\72l(https://x)` is a valid `url(`. Rather than normalise
// escapes (a decoder that gets one corner wrong is a bypass), when the input
// has a backslash AND its decoded form contains anything fetch-capable, the
// WHOLE stylesheet / attribute value is dropped. A backslash alone is fine.

/** True when `value` is a same-document `#fragment` reference. */
export function isLocalRef(value: string): boolean {
	const v = value.trim();
	return v.length > 1 && v.startsWith("#");
}

export type HrefAction = "keep" | "drop-attr" | "drop-element";

const HREF_ELEMENTS = new Set(["image", "use", "feimage"]);

/**
 * What to do with an `href` / `xlink:href` value on an element: links never
 * keep one; anything else keeps only a same-document `#fragment`; a remote
 * value on an element that fetches it (image, use, feImage) removes the element.
 */
export function hrefAction(localName: string, value: string): HrefAction {
	const name = localName.toLowerCase();
	if (name === "a") return "drop-attr";
	if (isLocalRef(value)) return "keep";
	return HREF_ELEMENTS.has(name) ? "drop-element" : "drop-attr";
}

const URL_REF = /url\s*\(\s*(?:"([^"]*)"|'([^']*)'|([^)"']*))/gi;

/**
 * True when an attribute value (fill, stroke, marker-end, filter, ...) holds a
 * `url(...)` that is not a same-document `#fragment`. A backslash in a value
 * that decodes to a `url(` is treated as remote (no escape normalisation).
 */
export function attrHasRemoteUrl(value: string): boolean {
	if (value.includes("\\") && /url\s*\(/i.test(decodeEscapes(value))) return true;
	for (const m of value.matchAll(URL_REF)) {
		if (!isLocalRef(m[1] ?? m[2] ?? m[3] ?? "")) return true;
	}
	return false;
}

const COMMENTS = /\/\*[\s\S]*?(?:\*\/|$)/g;
const ESCAPE = /\\(?:([0-9a-fA-F]{1,6})[ \t\r\n\f]?|([\s\S]))/g;
const FETCHY =
	/url\s*\(|@import|image-set\s*\(|cross-fade\s*\(|\bsrc\s*\(|element\s*\(|paint\s*\(/i;
const FETCH_FUNCS =
	/(?:-webkit-)?image-set\s*\(|cross-fade\s*\(|\bsrc\s*\(|element\s*\(|paint\s*\(/gi;

function decodeEscapes(css: string): string {
	return css.replace(ESCAPE, (_m, hex: string | undefined, ch: string | undefined) => {
		if (hex !== undefined) {
			const cp = Number.parseInt(hex, 16);
			return cp > 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : "\uFFFD";
		}
		return ch ?? "";
	});
}

/** Remove each `@import ...;` (to the next `;` outside quotes/parens, else the end). */
function stripImports(css: string): string {
	let out = "";
	let i = 0;
	while (i < css.length) {
		if (css.slice(i, i + 7).toLowerCase() === "@import") {
			let quote = "";
			let depth = 0;
			i += 7;
			while (i < css.length) {
				const c = css.charAt(i);
				i++;
				if (quote) {
					if (c === quote) quote = "";
				} else if (c === '"' || c === "'") quote = c;
				else if (c === "(") depth++;
				else if (c === ")") depth = Math.max(0, depth - 1);
				else if (c === ";" && depth === 0) break;
			}
			continue;
		}
		out += css.charAt(i);
		i++;
	}
	return out;
}

const URL_CALL = /url\(\s*(?:"([^"]*)"|'([^']*)'|([^)"']*))\s*\)/gi;

/**
 * Make `css` incapable of fetching: drop `@import`, replace every `url(...)`
 * that is not a `#fragment` with `none`, and disarm other fetching functions.
 * Comments are removed first so `u/**\/rl(` tricks cannot straddle them.
 */
export function scrubCss(css: string): string {
	let s = css.replace(COMMENTS, "");
	if (s.includes("\\") && FETCHY.test(decodeEscapes(s))) return "";
	s = stripImports(s);
	s = s.replace(
		URL_CALL,
		(m, dq: string | undefined, sq: string | undefined, bare: string | undefined) =>
			isLocalRef(dq ?? sq ?? bare ?? "") ? m : "none",
	);
	s = s.replace(FETCH_FUNCS, "invalid(");
	// Anything left that still looks like url( must be followed by a #ref.
	s = s.replace(/url\s*\((?!\s*["']?\s*#)/gi, "invalid(");
	return s;
}

// The ONE place Mermaid's SVG reaches the DOM (#861, layer two). Mermaid's own
// `securityLevel: "strict"` is layer one; this assumes it failed. The webview
// has no CSP and has Tauri IPC, so: sanitise with DOMPurify's SVG profile,
// then scrub every `<style>` and `style=""` of fetch-capable CSS.
//
// DOMPurify 3.5 findings: its svg profile ALLOWS `<style>` (so mermaid's
// diagram styling survives and needs the CSS scrub) and ALSO allows
// `<foreignObject>` (in its svg tag list), so it is forbidden explicitly.
// Event-handler attributes (on*) are not in the attribute allowlist, so
// DOMPurify drops them by default; nothing here re-adds them.

import type { Config } from "dompurify";
import DOMPurify from "dompurify";
import { attrHasRemoteUrl, hrefAction, scrubCss } from "./mdMermaidScrub.ts";

const SVG_SINK_CONFIG = {
	USE_PROFILES: { svg: true, svgFilters: true },
	FORBID_TAGS: ["script", "foreignObject", "iframe"],
	// No data-* (the preview's click handler acts on data-md-*), except the two
	// mermaid's own stylesheet selectors depend on: [data-look=...], [data-color-id=...].
	ALLOW_DATA_ATTR: false,
	ADD_ATTR: ["data-look", "data-color-id"],
} satisfies Config;

const XLINK_NS = "http://www.w3.org/1999/xlink";

/** Apply `hrefAction` to every spelling of href; true when the element must go. */
function scrubHrefs(el: Element): boolean {
	const spellings = [
		{ value: el.getAttribute("href"), remove: () => el.removeAttribute("href") },
		{
			value: el.getAttributeNS(XLINK_NS, "href"),
			remove: () => el.removeAttributeNS(XLINK_NS, "href"),
		},
		{ value: el.getAttribute("xlink:href"), remove: () => el.removeAttribute("xlink:href") },
	];
	for (const { value, remove } of spellings) {
		if (value === null) continue;
		const action = hrefAction(el.localName, value);
		if (action === "drop-element") return true;
		if (action === "drop-attr") remove();
	}
	return false;
}

function scrubFragment(frag: DocumentFragment): void {
	for (const el of Array.from(frag.querySelectorAll("*"))) {
		if (el.localName.toLowerCase() === "style") {
			el.textContent = scrubCss(el.textContent ?? "");
		}
		const style = el.getAttribute("style");
		if (style !== null) el.setAttribute("style", scrubCss(style));
		if (scrubHrefs(el)) {
			el.remove();
			continue;
		}
		for (const attr of Array.from(el.attributes)) {
			if (attrHasRemoteUrl(attr.value)) el.removeAttribute(attr.name);
		}
	}
}

/** Sanitise `svg` into a fragment that cannot run script or fetch. */
function sanitizeSvgToFragment(svg: string): DocumentFragment {
	const frag: DocumentFragment | null = DOMPurify.sanitize(svg, {
		...SVG_SINK_CONFIG,
		RETURN_DOM_FRAGMENT: true,
	});
	if (!frag) return document.createDocumentFragment();
	scrubFragment(frag);
	return frag;
}

/** Sanitised + scrubbed markup of `svg`; touches no live DOM. The cache stores this. */
export function sanitizeMermaidSvg(svg: string): string {
	const probe = document.createElement("div");
	probe.append(sanitizeSvgToFragment(svg));
	return probe.innerHTML;
}

/**
 * Replace `host`'s children with the diagram. The one place SVG reaches the
 * live DOM: `svg` is always re-sanitised here, so even a cache hit passes
 * through the sink.
 */
export function paintMermaidSvg(host: HTMLElement, svg: string): void {
	host.replaceChildren(sanitizeSvgToFragment(svg));
}

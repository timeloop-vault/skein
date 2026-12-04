// Second layer over mdRender's output (#861): DOMPurify with an allowlist of
// exactly what the renderer can emit. No href, src or style; no script-capable
// tags. DOMPurify needs a DOM, so this runs in the webview only.

import type { Config } from "dompurify";
import DOMPurify from "dompurify";

export const MD_PURIFY_CONFIG = {
	ALLOWED_TAGS: [
		"h1",
		"h2",
		"h3",
		"h4",
		"h5",
		"h6",
		"p",
		"a",
		"img",
		"span",
		"div",
		"pre",
		"code",
		"blockquote",
		"ul",
		"ol",
		"li",
		"table",
		"thead",
		"tbody",
		"tr",
		"th",
		"td",
		"em",
		"strong",
		"s",
		"del",
		"hr",
		"br",
		"input",
	],
	ALLOWED_ATTR: [
		"class",
		"alt",
		"title",
		"align",
		"start",
		"type",
		"checked",
		"disabled",
		"colspan",
		"rowspan",
		"data-md-link",
		"data-md-url",
		"data-md-slug",
		"data-md-path",
		"data-md-img",
		"data-md-anchor",
		"data-md-mermaid",
	],
	ALLOW_DATA_ATTR: false,
	ALLOW_ARIA_ATTR: false,
	ALLOW_UNKNOWN_PROTOCOLS: false,
} satisfies Config;

export function sanitizeMarkdownHtml(html: string): string {
	return DOMPurify.sanitize(html, MD_PURIFY_CONFIG);
}

// The one sanctioned way Markdown reaches the DOM (#861). The webview has no
// CSP and has Tauri IPC, so file-derived HTML is only ever assigned here,
// and only after `sanitizeMarkdownHtml(renderMarkdown(...))`.

import { type RenderContext, renderMarkdown } from "./mdRender.ts";
import { sanitizeMarkdownHtml } from "./mdSanitize.ts";

/** Render `source`, sanitise the result and replace `root`'s children with it. */
export function paintMarkdown(root: HTMLElement, source: string, ctx: RenderContext): void {
	const safe = sanitizeMarkdownHtml(renderMarkdown(source, ctx));
	root.innerHTML = safe;
}

/** Make links keyboard-reachable. Done in the DOM, after sanitising. */
export function markLinksFocusable(root: HTMLElement): void {
	for (const a of root.querySelectorAll<HTMLElement>("a[data-md-link]")) {
		if (a.dataset["mdLink"] === "blocked") continue;
		a.setAttribute("tabindex", "0");
		a.setAttribute("role", "link");
	}
}

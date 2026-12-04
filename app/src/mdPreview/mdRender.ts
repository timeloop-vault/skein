// Markdown -> HTML string for the Files preview (#861). Pure: no DOM.
// Raw HTML is never interpreted (html: false) and the output carries no live
// href or src: link and image targets live in data-md-* attributes only, for a
// component to act on. mdSanitize.ts is the second layer over this string.

import type { MarkdownItOptions as Options, Renderer, Token } from "markdown-it";
import MarkdownIt from "markdown-it";
import { classifyImage, classifyLink, slugify } from "./mdTargets.ts";

export interface RenderContext {
	fileAbsPath: string;
	roomCwd: string;
}

type RenderEnv = RenderContext &
	Record<string, unknown> & {
		used: Set<string>;
		counts: Map<string, number>;
	};

const md = new MarkdownIt({
	html: false,
	linkify: true,
	typographer: false,
});
const esc = md.utils.escapeHtml;

function str(v: string | number | null | undefined): string {
	return v === null || v === undefined ? "" : String(v);
}

function envOf(env: unknown): RenderEnv {
	return env as RenderEnv;
}

md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
	const token = tokens[idx] as Token;
	const e = envOf(env);
	const href = str(token.attrGet("href"));
	const title = str(token.attrGet("title"));
	const target = classifyLink(href, e.fileAbsPath, e.roomCwd);
	token.attrs = null;
	token.attrSet("data-md-link", target.kind);
	if (target.kind === "external") {
		token.attrSet("data-md-url", target.url);
		token.attrSet("title", href);
	} else if (target.kind === "anchor") {
		token.attrSet("data-md-slug", target.slug);
	} else if (target.kind === "file") {
		token.attrSet("data-md-path", target.absPath);
		if (target.slug !== undefined) token.attrSet("data-md-slug", target.slug);
	}
	if ((target.kind === "anchor" || target.kind === "file") && title) {
		token.attrSet("title", title);
	}
	return self.renderToken(tokens, idx, options);
};

md.renderer.rules.image = (tokens, idx, options, env, self) => {
	const token = tokens[idx] as Token;
	const e = envOf(env);
	const src = str(token.attrGet("src"));
	const title = str(token.attrGet("title"));
	const alt = self.renderInlineAsText(token.children ?? [], options, env);
	const target = classifyImage(src, e.fileAbsPath, e.roomCwd);
	if (target.kind === "local") {
		const t = title ? ` title="${esc(title)}"` : "";
		return `<img data-md-img="local" data-md-path="${esc(target.absPath)}" alt="${esc(alt)}"${t}>`;
	}
	if (target.kind === "remote") {
		return `<span class="md-img-remote" data-md-img="remote" title="${esc(target.url)}">image not loaded (remote): ${esc(alt || target.url)}</span>`;
	}
	return `<span class="md-img-blocked">${esc(alt)}</span>`;
};

const defaultFence = md.renderer.rules.fence;
md.renderer.rules.fence = (tokens, idx, options, env, self) => {
	const token = tokens[idx] as Token;
	const lang = token.info.trim().split(/\s+/)[0]?.toLowerCase();
	if (lang === "mermaid") {
		return `<div class="md-mermaid" data-md-mermaid><pre><code>${esc(token.content)}</code></pre></div>\n`;
	}
	return defaultFence
		? defaultFence(tokens, idx, options, env, self)
		: self.renderToken(tokens, idx, options);
};

md.renderer.rules.heading_open = (tokens, idx, options, env, self) => {
	const token = tokens[idx] as Token;
	const e = envOf(env);
	const inline = tokens[idx + 1];
	const text = inline?.children ? self.renderInlineAsText(inline.children, options, env) : "";
	const base = slugify(text);
	if (base !== "") {
		let slug = base;
		while (e.used.has(slug)) {
			const n = (e.counts.get(base) ?? 0) + 1;
			e.counts.set(base, n);
			slug = `${base}-${n}`;
		}
		e.used.add(slug);
		token.attrSet("data-md-anchor", slug);
	}
	return self.renderToken(tokens, idx, options);
};

// Table alignment: markdown-it emits style="text-align:x"; style stays
// forbidden downstream, so turn it into the align attribute here.
function cellOpen(
	tokens: Token[],
	idx: number,
	options: Required<Options>,
	_env: unknown,
	self: Renderer,
): string {
	const token = tokens[idx] as Token;
	const style = str(token.attrGet("style"));
	const m = /text-align:\s*(left|center|right)/.exec(style);
	token.attrs = (token.attrs ?? []).filter(([k]) => k !== "style");
	if (m?.[1]) token.attrSet("align", m[1]);
	return self.renderToken(tokens, idx, options);
}
md.renderer.rules.th_open = cellOpen;
md.renderer.rules.td_open = cellOpen;

// GFM task lists: "[ ] " / "[x] " at the start of a list item's text.
md.core.ruler.push("md_task_lists", (state) => {
	const tokens = state.tokens;
	for (let i = 0; i < tokens.length; i++) {
		const li = tokens[i] as Token;
		if (li.type !== "list_item_open") continue;
		const para = tokens[i + 1];
		const inline = tokens[i + 2];
		if (para?.type !== "paragraph_open" || inline?.type !== "inline") continue;
		const first = inline.children?.[0];
		if (first?.type !== "text") continue;
		const m = /^\[([ xX])\] /.exec(first.content);
		if (!m) continue;
		first.content = first.content.slice(4);
		inline.content = inline.content.slice(4);
		const box = new state.Token("md_task_checkbox", "input", 0);
		box.meta = { checked: m[1] !== " " };
		inline.children?.unshift(box);
		li.attrJoin("class", "md-task");
	}
});
md.renderer.rules.md_task_checkbox = (tokens, idx) => {
	const checked = (tokens[idx] as Token).meta?.checked === true;
	return `<input type="checkbox" disabled${checked ? " checked" : ""}> `;
};

export function renderMarkdown(source: string, ctx: RenderContext): string {
	const env: RenderEnv = {
		fileAbsPath: ctx.fileAbsPath,
		roomCwd: ctx.roomCwd,
		used: new Set(),
		counts: new Map(),
	};
	return md.render(source, env as unknown as Record<string, never>);
}

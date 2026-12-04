import { describe, expect, it } from "vitest";
import { renderMarkdown } from "./mdRender.ts";

const ctx = { fileAbsPath: "/home/u/r/docs/a.md", roomCwd: "/home/u/r" };

const HOSTILE = [
	"<script>alert(1)</script>",
	"",
	"<img src=x onerror=alert(1)>",
	"",
	'<iframe src="https://evil.example"></iframe>',
	"",
	"[x](javascript:alert(1))",
	"",
	"[x](JaVaScRiPt:alert(1))",
	"",
	"![x](javascript:alert(1))",
	"",
	"![x](https://evil.example/t.png)",
	"",
	'<a href="javascript:alert(1)">x</a>',
	"",
	"<javascript:alert(1)>",
	"",
	'[t](https://ok.example "a\\" onmouseover=\\"alert(1)")',
	"",
	'![a" onmouseover="alert(1)](pic.png "t\\" onerror=\\"alert(1)")',
	"",
	"[`x`](other.md 'q\" onmouseover=\"alert(1)')",
	"",
	"```mermaid",
	"graph TD",
	"  A --> B",
	"  click A call alert(1)",
	"</code></pre><script>alert(1)</script>",
	"```",
	"",
	"# <img src=x onerror=1>",
	"",
	"| a | b |",
	"|:-:|--:|",
	"| <b onclick=x> | 2 |",
].join("\n");

function openingTags(html: string): string[] {
	return html.match(/<[a-zA-Z][^>]*>/g) ?? [];
}

describe("renderMarkdown hostile input", () => {
	const out = renderMarkdown(HOSTILE, ctx);

	it("has no script or iframe tag, and no href/src/style on any real tag", () => {
		expect(out).not.toMatch(/<script/i);
		expect(out).not.toMatch(/<iframe/i);
		// Escaped text may still say ` href=`; real tags may not.
		for (const tag of openingTags(out)) {
			const bare = tag.replace(/"[^"]*"/g, '""');
			expect(bare, tag).not.toMatch(/\s(href|src|style)\s*=/i);
		}
	});
	it("has no on* attribute on any real tag", () => {
		for (const tag of openingTags(out)) {
			// Strip quoted values so text inside escaped attributes cannot match.
			const bare = tag.replace(/"[^"]*"/g, '""');
			expect(bare, tag).not.toMatch(/\son[a-z]+\s*=/i);
		}
	});
	it("shows raw HTML as escaped text", () => {
		expect(out).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
		expect(out).toContain("&lt;img src=x onerror=alert(1)&gt;");
		expect(out).toContain("&lt;iframe");
	});
	it("escapes attribute payloads", () => {
		expect(out).not.toContain('" onmouseover="');
		expect(out).not.toContain('" onerror="');
	});
	it("keeps the mermaid payload as escaped text inside the wrapper", () => {
		expect(out).toContain('<div class="md-mermaid" data-md-mermaid><pre><code>graph TD');
		expect(out).toContain("click A call alert(1)");
		expect(out).toContain("&lt;/code&gt;&lt;/pre&gt;&lt;script&gt;");
	});
	it("does not load remote images", () => {
		expect(out).toContain('class="md-img-remote"');
		expect(out).toContain("image not loaded (remote): x");
	});
});

describe("renderMarkdown normal input", () => {
	it("anchors headings and dedupes, per render call", () => {
		const src = "# Intro\n\n## Intro\n\n## Intro\n\n### Café Ünï";
		const out = renderMarkdown(src, ctx);
		expect(out).toContain('<h1 data-md-anchor="intro">');
		expect(out).toContain('<h2 data-md-anchor="intro-1">');
		expect(out).toContain('<h2 data-md-anchor="intro-2">');
		expect(out).toContain('data-md-anchor="café-ünï"');
		expect(out).not.toMatch(/\sid=/);
		expect(renderMarkdown("# Intro", ctx)).toContain('data-md-anchor="intro"');
	});
	it("uses align instead of style on table cells", () => {
		const out = renderMarkdown("| a | b | c |\n|:--|:-:|--:|\n| 1 | 2 | 3 |", ctx);
		expect(out).toContain('<th align="left">');
		expect(out).toContain('<th align="center">');
		expect(out).toContain('<td align="right">');
		expect(out).not.toContain("style=");
	});
	it("renders task list checkboxes", () => {
		const out = renderMarkdown("- [ ] todo\n- [x] done\n- [X] Done\n- plain", ctx);
		expect(out).toContain('<li class="md-task"><input type="checkbox" disabled> todo</li>');
		expect(out).toContain('<li class="md-task"><input type="checkbox" disabled checked> done</li>');
		expect(out.match(/ checked>/g)).toHaveLength(2);
		expect(out).toContain("<li>plain</li>");
	});
	it("wraps mermaid fences (case-insensitive) and leaves others", () => {
		const out = renderMarkdown("```Mermaid\nA-->B\n```\n\n```ts\nlet a<b;\n```", ctx);
		expect(out).toContain(
			'<div class="md-mermaid" data-md-mermaid><pre><code>A--&gt;B\n</code></pre></div>',
		);
		expect(out).toContain('<code class="language-ts">let a&lt;b;');
	});
	it("classifies links", () => {
		const out = renderMarkdown(
			"[f](sub/b.md#top) [e](https://x.example/p) [a](#intro) [r](/src/c.md) [b](../../../x.md) [m](mailto:a@b.example)",
			ctx,
		);
		expect(out).toContain(
			'<a data-md-link="file" data-md-path="/home/u/r/docs/sub/b.md" data-md-slug="top">',
		);
		expect(out).toContain(
			'<a data-md-link="external" data-md-url="https://x.example/p" title="https://x.example/p">',
		);
		expect(out).toContain('<a data-md-link="anchor" data-md-slug="intro">');
		expect(out).toContain('<a data-md-link="file" data-md-path="/home/u/r/src/c.md">');
		expect(out).toContain('<a data-md-link="blocked">b</a>');
		expect(out).toContain('data-md-url="mailto:a@b.example"');
	});
	it("linkifies bare URLs as external", () => {
		expect(renderMarkdown("see https://x.example/a", ctx)).toContain(
			'data-md-link="external" data-md-url="https://x.example/a"',
		);
	});
	it("local images carry only data attributes and the title", () => {
		const out = renderMarkdown('![the alt](img/p.png "cap")', ctx);
		expect(out).toContain(
			'<img data-md-img="local" data-md-path="/home/u/r/docs/img/p.png" alt="the alt" title="cap">',
		);
	});
	it("blocked image renders alt text in a span", () => {
		const out = renderMarkdown("![ev](data:image/png;base64,AAAA)", ctx);
		expect(out).toContain('<span class="md-img-blocked">ev</span>');
	});
});

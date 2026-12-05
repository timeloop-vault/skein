// Draws fenced `mermaid` blocks (#861). The painted HTML holds
// `<div class="md-mermaid" data-md-mermaid><pre><code>SOURCE</code></pre></div>`;
// this swaps each for a diagram, or an error line above the source. Mermaid is
// a dynamic import so it never lands in the main bundle, and is not even
// loaded for a document without diagrams (or with every diagram cached).

import type { MermaidConfig } from "mermaid";
import { paintMermaidSvg, sanitizeMermaidSvg } from "./mdMermaidSink.ts";
import { cacheKey, errorText, makeIdFactory, SvgCache } from "./mdMermaidUtil.ts";

type Mermaid = typeof import("mermaid").default;

let mermaidPromise: Promise<Mermaid> | null = null;
let configuredDark: boolean | null = null;
const cache = new SvgCache();
const nextId = makeIdFactory();

/**
 * Keys a diagram's `%%{init}%%` or frontmatter `config:` may not override (both
 * go through mermaid's addDirective -> sanitize, which deletes listed keys at
 * any depth). First six = mermaid 12.x's defaults. `themeVariables`/`look`/
 * `theme` are locked because their values reach `<style>` and rough.js attrs.
 */
export const MERMAID_SECURE_KEYS = [
	"secure",
	"securityLevel",
	"startOnLoad",
	"maxTextSize",
	"suppressErrorRendering",
	"maxEdges",
	"themeCSS",
	"themeVariables",
	"theme",
	"look",
	"darkMode",
	"layout",
	"handDrawnSeed",
	"fontFamily",
	"altFontFamily",
	"htmlLabels",
	"flowchart",
	"dompurifyConfig",
];

export function mermaidConfig(dark: boolean): MermaidConfig {
	return {
		startOnLoad: false,
		securityLevel: "strict",
		theme: dark ? "dark" : "default",
		// mermaid 12 defaults to the bundled ELK layout; keep 11.x's look.
		layout: "dagre",
		look: "classic",
		htmlLabels: false,
		flowchart: { htmlLabels: false },
		secure: MERMAID_SECURE_KEYS,
	};
}

function loadMermaid(): Promise<Mermaid> {
	mermaidPromise ??= import("mermaid").then((m) => m.default);
	mermaidPromise.catch(() => {
		mermaidPromise = null; // let a later paint retry
	});
	return mermaidPromise;
}

function sourceOf(block: HTMLElement): string | null {
	const code = block.querySelector("pre > code");
	return code ? (code.textContent ?? "") : null;
}

function showError(block: HTMLElement, message: string): void {
	for (const old of block.querySelectorAll(".md-mermaid-error")) old.remove();
	const div = block.ownerDocument.createElement("div");
	div.className = "md-mermaid-error";
	div.setAttribute("role", "alert");
	div.textContent = message;
	block.prepend(div);
}

function removeStrays(id: string): void {
	for (const sel of [`#d${id}`, `#${id}`]) {
		for (const el of document.body.querySelectorAll(sel)) {
			// Only direct body children: never something inside the preview.
			if (el.parentElement === document.body) el.remove();
		}
	}
}

export async function enhanceMermaid(
	root: HTMLElement,
	opts: { dark: boolean; signal: AbortSignal },
): Promise<void> {
	const { dark, signal } = opts;
	const blocks = Array.from(root.querySelectorAll<HTMLElement>("[data-md-mermaid]"));
	if (blocks.length === 0) return;

	for (const block of blocks) {
		if (signal.aborted) return;
		const source = sourceOf(block);
		if (source === null) continue; // already drawn
		const key = cacheKey(dark, source);
		const hit = cache.get(key);
		if (hit !== undefined) {
			paintMermaidSvg(block, hit);
			continue;
		}
		await enqueue(() => drawBlock(block, source, key, dark, signal));
	}
}

// All mermaid work (initialize + parse + render) runs one job at a time, so
// `initialize` never runs while another run's render is in flight.
let queue: Promise<void> = Promise.resolve();

function enqueue(job: () => Promise<void>): Promise<void> {
	const run = queue.then(job);
	queue = run.catch(() => {});
	return run;
}

async function drawBlock(
	block: HTMLElement,
	source: string,
	key: string,
	dark: boolean,
	signal: AbortSignal,
): Promise<void> {
	if (signal.aborted) return; // aborted while queued
	try {
		const mermaid = await loadMermaid();
		if (signal.aborted) return;
		if (configuredDark !== dark) {
			mermaid.initialize(mermaidConfig(dark));
			configuredDark = dark;
		}
		await mermaid.parse(source);
		if (signal.aborted) return;
		const id = nextId();
		let svg: string;
		try {
			({ svg } = await mermaid.render(id, source));
		} finally {
			removeStrays(id);
		}
		// Never cache or paint a render made under the other theme.
		if (configuredDark !== dark) return;
		// Cache first: an aborted run's finished render is still worth keeping.
		const clean = sanitizeMermaidSvg(svg);
		cache.set(key, clean);
		if (signal.aborted) return;
		paintMermaidSvg(block, clean);
	} catch (err: unknown) {
		if (signal.aborted) return;
		showError(block, errorText(err));
	}
}

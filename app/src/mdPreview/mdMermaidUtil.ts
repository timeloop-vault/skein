// Small pure helpers for the Mermaid enhancer (#861): the render cache, ids,
// and turning whatever mermaid threw into one readable line.

export const MERMAID_CACHE_CAP = 50;

export function cacheKey(dark: boolean, source: string): string {
	return `${dark}\n${source}`;
}

/** Insertion-ordered cache that drops the oldest entry past `cap`. */
export class SvgCache {
	private readonly map = new Map<string, string>();
	constructor(private readonly cap = MERMAID_CACHE_CAP) {}

	get(key: string): string | undefined {
		return this.map.get(key);
	}

	set(key: string, svg: string): void {
		this.map.delete(key);
		this.map.set(key, svg);
		while (this.map.size > this.cap) {
			const oldest = this.map.keys().next();
			if (oldest.done) break;
			this.map.delete(oldest.value);
		}
	}

	get size(): number {
		return this.map.size;
	}
}

/** Unique per render call; also a valid XML id and CSS identifier. */
export function makeIdFactory(prefix = "skmmd"): () => string {
	let n = 0;
	return () => `${prefix}-${++n}`;
}

const MAX_ERROR_CHARS = 600;

/** One displayable string out of whatever a failed parse/render threw. */
export function errorText(err: unknown): string {
	let text = "";
	if (typeof err === "string") text = err;
	else if (err instanceof Error) text = err.message;
	else if (err && typeof err === "object") {
		const o = err as { message?: unknown; str?: unknown };
		if (typeof o.message === "string") text = o.message;
		else if (typeof o.str === "string") text = o.str;
	}
	text = text.trim();
	if (!text) return "Diagram could not be rendered";
	return text.length > MAX_ERROR_CHARS ? `${text.slice(0, MAX_ERROR_CHARS)}…` : text;
}

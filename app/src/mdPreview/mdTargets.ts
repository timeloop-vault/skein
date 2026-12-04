// Link and image target classification for the Markdown preview (#861).
// Pure: no DOM, no Tauri. The preview never emits a live href/src, so this is
// the one place that decides what a link or image in a document may point at.

export type LinkTarget =
	| { kind: "external"; url: string }
	| { kind: "anchor"; slug: string }
	| { kind: "file"; absPath: string; slug?: string }
	| { kind: "blocked" };

export type ImageTarget =
	| { kind: "local"; absPath: string }
	| { kind: "remote"; url: string }
	| { kind: "blocked" };

const BLOCKED = { kind: "blocked" } as const;
const EXTERNAL_SCHEMES = new Set(["http", "https", "mailto"]);
const SCHEME_RE = /^([a-zA-Z][a-zA-Z0-9+.-]*):/;
// biome-ignore lint/suspicious/noControlCharactersInRegex: stripping control chars is the point
const CONTROL_RE = /[\u0000-\u001f\u007f]/g;

interface AbsPath {
	root: string;
	segs: string[];
	win: boolean;
	sep: string;
}

/** Parse an absolute path (Windows drive, UNC, or POSIX). Null if not absolute. */
function parseAbs(path: string): AbsPath | null {
	const sep = path.includes("\\") ? "\\" : "/";
	const fwd = path.replace(/\\/g, "/");
	const drive = /^([A-Za-z]:)(?:\/|$)(.*)$/.exec(fwd);
	if (drive) {
		return { root: drive[1] ?? "", segs: split(drive[2] ?? ""), win: true, sep };
	}
	if (fwd.startsWith("//")) {
		const parts = split(fwd.slice(2));
		const host = parts[0];
		const share = parts[1];
		if (host === undefined) return null;
		return {
			root: `//${host}${share === undefined ? "" : `/${share}`}`,
			segs: parts.slice(2),
			win: true,
			sep,
		};
	}
	if (fwd.startsWith("/")) {
		return { root: "", segs: split(fwd), win: false, sep: "/" };
	}
	return null;
}

function split(p: string): string[] {
	return p.split("/").filter((s) => s !== "" && s !== ".");
}

function normSegs(base: string[], rel: string[]): string[] | null {
	const out = [...base];
	for (const s of rel) {
		if (s === ".") continue;
		if (s === "..") {
			if (out.length === 0) return null;
			out.pop();
		} else out.push(s);
	}
	return out;
}

function same(a: string, b: string, win: boolean): boolean {
	return win ? a.toLowerCase() === b.toLowerCase() : a === b;
}

function within(room: AbsPath, root: string, segs: string[]): boolean {
	if (!same(room.root, root, room.win)) return false;
	if (segs.length < room.segs.length) return false;
	return room.segs.every((s, i) => same(s, segs[i] ?? "", room.win));
}

function build(root: string, segs: string[], sep: string, win: boolean): string {
	if (!win) return `/${segs.join("/")}`;
	const joined = segs.join(sep);
	const head = sep === "\\" ? root.replace(/\//g, "\\") : root;
	return joined === "" ? `${head}${sep}` : `${head}${sep}${joined}`;
}

/** Strip what a browser strips before reading a scheme. */
function clean(raw: string): string {
	return raw.trim().replace(CONTROL_RE, "");
}

function decode(s: string): string | null {
	try {
		return decodeURIComponent(s);
	} catch {
		return null;
	}
}

interface Resolved {
	absPath: string;
	slug?: string;
}

/** Resolve a relative or root-relative reference to a path inside the room. */
function resolveLocal(ref: string, fileAbsPath: string, roomCwd: string): Resolved | null {
	if (ref === "") return null;
	const file = parseAbs(fileAbsPath);
	const room = parseAbs(roomCwd);
	if (!file || !room) return null;
	let pathPart = ref;
	let frag = "";
	const hash = pathPart.indexOf("#");
	if (hash >= 0) {
		frag = pathPart.slice(hash + 1);
		pathPart = pathPart.slice(0, hash);
	}
	const q = pathPart.indexOf("?");
	if (q >= 0) pathPart = pathPart.slice(0, q);
	const decodedPath = decode(pathPart);
	const decodedFrag = decode(frag);
	if (decodedPath === null || decodedFrag === null) return null;
	if (decodedPath === "" || decodedPath.includes("\0")) return null;
	const fwd = decodedPath.replace(/\\/g, "/");
	// `//host/x`, `C:/x` and scheme-lookalikes (also after decoding).
	if (fwd.startsWith("//")) return null;
	const rootRel = fwd.startsWith("/");
	// A colon before the first "/", "?" or "#" reads as a scheme to some
	// parsers (`&#x6A;avascript:` and friends); refuse rather than guess.
	// Only the part before the fragment; `&#` is an entity, not a fragment.
	const refHead = ref.replace(/(?<!&)#[\s\S]*$/, "");
	if (/^[^/?]*:/.test(fwd) || /^[^/?]*:/.test(refHead)) return null;
	const rel = split(fwd);
	if (rel.length === 0 && !rootRel) return null;
	if (rel.some((s) => s.includes(":"))) return null;
	let base: AbsPath;
	if (rootRel) base = room;
	else {
		base = { ...file, segs: file.segs.slice(0, -1) };
	}
	const segs = normSegs(
		base.segs,
		fwd.split("/").filter((s) => s !== ""),
	);
	if (!segs) return null;
	if (!within(room, base.root, segs)) return null;
	const absPath = build(base.root, segs, file.sep, base.win);
	return decodedFrag === "" ? { absPath } : { absPath, slug: decodedFrag };
}

export function classifyLink(href: string, fileAbsPath: string, roomCwd: string): LinkTarget {
	const s = clean(href);
	if (s === "") return BLOCKED;
	if (s.startsWith("#")) {
		const slug = decode(s.slice(1));
		return slug === null ? BLOCKED : { kind: "anchor", slug };
	}
	const scheme = SCHEME_RE.exec(s);
	if (scheme) {
		const name = (scheme[1] ?? "").toLowerCase();
		return EXTERNAL_SCHEMES.has(name) ? { kind: "external", url: s } : BLOCKED;
	}
	const r = resolveLocal(s, fileAbsPath, roomCwd);
	if (!r) return BLOCKED;
	return r.slug === undefined
		? { kind: "file", absPath: r.absPath }
		: { kind: "file", absPath: r.absPath, slug: r.slug };
}

export function classifyImage(src: string, fileAbsPath: string, roomCwd: string): ImageTarget {
	const s = clean(src);
	if (s === "") return BLOCKED;
	const scheme = SCHEME_RE.exec(s);
	if (scheme) {
		const name = (scheme[1] ?? "").toLowerCase();
		return name === "http" || name === "https" ? { kind: "remote", url: s } : BLOCKED;
	}
	const r = resolveLocal(s, fileAbsPath, roomCwd);
	return r ? { kind: "local", absPath: r.absPath } : BLOCKED;
}

/** GitHub-style heading slug. */
export function slugify(headingText: string): string {
	return headingText
		.trim()
		.toLowerCase()
		.replace(/[^\p{L}\p{N}\p{M}_\- ]/gu, "")
		.replace(/ /g, "-");
}

/** Index of the anchor `slug` names: an exact match first, then its slugified form. */
export function findAnchorIndex(
	anchors: readonly string[],
	slug: string,
	slugifyFn: (s: string) => string = slugify,
): number {
	const exact = anchors.indexOf(slug);
	return exact >= 0 ? exact : anchors.indexOf(slugifyFn(slug));
}

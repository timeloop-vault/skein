import { describe, expect, it } from "vitest";
import { classifyImage, classifyLink, findAnchorIndex, slugify } from "./mdTargets.ts";

const WIN_FILE = "C:\\r\\docs\\guide\\a.md";
const WIN_ROOM = "C:\\r";
const WINF_FILE = "C:/r/docs/guide/a.md";
const WINF_ROOM = "C:/r";
const POSIX_FILE = "/home/u/r/docs/guide/a.md";
const POSIX_ROOM = "/home/u/r";

const blocked = { kind: "blocked" };

describe("classifyLink external", () => {
	it.each([
		"http://x.example/a",
		"https://x.example/a?b#c",
		"mailto:a@b.example",
		"HTTPS://X.example",
		"  https://x.example  ",
	])("%s", (h) => {
		const r = classifyLink(h, POSIX_FILE, POSIX_ROOM);
		expect(r.kind).toBe("external");
		expect(r).toEqual({ kind: "external", url: h.trim() });
	});
	it("strips embedded tab/newline before reading the scheme", () => {
		expect(classifyLink("ht\ttps://x.example", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "external",
			url: "https://x.example",
		});
	});
});

describe("classifyLink blocked", () => {
	it.each([
		"",
		"   ",
		"javascript:alert(1)",
		" JaVaScRiPt:alert(1)",
		"java\tscript:alert(1)",
		"java\nscript:alert(1)",
		"\u0001javascript:alert(1)",
		"&#x6A;avascript:alert(1)",
		"data:text/html,x",
		"vbscript:x",
		"file:///etc/passwd",
		"ftp://x.example",
		"//evil.example/x",
		"\\\\host\\share\\x",
		"C:\\Windows\\x",
		"C:/Windows/x",
		"%2F%2Fevil.example/x",
		"%E0%A4%A",
		"#%E0%A4%A",
		"?only=query",
		"../../../etc/passwd",
		"%2e%2e/%2e%2e/%2e%2e/x.md",
		"..%2f..%2f..%2fx.md",
		"..%5c..%5c..%5cx.md",
		"a%00b.md",
	])("%j", (h) => {
		for (const [f, r] of [
			[POSIX_FILE, POSIX_ROOM],
			[WIN_FILE, WIN_ROOM],
		] as const) {
			expect(classifyLink(h, f, r)).toEqual(blocked);
		}
	});
});

describe("classifyLink anchor", () => {
	it("decodes the fragment", () => {
		expect(classifyLink("#my-section", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "anchor",
			slug: "my-section",
		});
		expect(classifyLink("#caf%C3%A9", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "anchor",
			slug: "café",
		});
	});
});

describe("classifyLink file", () => {
	it("resolves relative to the file, POSIX", () => {
		expect(classifyLink("b.md", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "file",
			absPath: "/home/u/r/docs/guide/b.md",
		});
		expect(classifyLink("../x/./c.md#top?", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "file",
			absPath: "/home/u/r/docs/x/c.md",
			slug: "top?",
		});
	});
	it("keeps backslash separators for a backslash file path", () => {
		expect(classifyLink("../x/c.md", WIN_FILE, WIN_ROOM)).toEqual({
			kind: "file",
			absPath: "C:\\r\\docs\\x\\c.md",
		});
	});
	it("keeps forward slashes for a forward-slash Windows path", () => {
		expect(classifyLink("sub/c.md", WINF_FILE, WINF_ROOM)).toEqual({
			kind: "file",
			absPath: "C:/r/docs/guide/sub/c.md",
		});
	});
	it("Windows paths compare case-insensitively against the room", () => {
		expect(classifyLink("../x.md", "c:\\R\\docs\\a.md", "C:\\r").kind).toBe("file");
	});
	it("root-relative resolves against the room", () => {
		expect(classifyLink("/src/x.md", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "file",
			absPath: "/home/u/r/src/x.md",
		});
		expect(classifyLink("/src/x.md", WIN_FILE, WIN_ROOM)).toEqual({
			kind: "file",
			absPath: "C:\\r\\src\\x.md",
		});
	});
	it("percent-decodes and drops the query", () => {
		expect(classifyLink("my%20doc.md?x=1#a%20b", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "file",
			absPath: "/home/u/r/docs/guide/my doc.md",
			slug: "a b",
		});
	});
	it("allows reaching the room root but not above it", () => {
		expect(classifyLink("../../x.md", POSIX_FILE, POSIX_ROOM).kind).toBe("file");
		expect(classifyLink("../../../x.md", POSIX_FILE, POSIX_ROOM)).toEqual(blocked);
		expect(classifyLink("../../../x.md", WIN_FILE, WIN_ROOM)).toEqual(blocked);
	});
	it("blocks a sibling directory sharing the room's name prefix", () => {
		expect(classifyLink("../../r2/x.md", "/home/u/r/a/b.md", "/home/u/r")).toEqual(blocked);
	});
	it("blocks a file that is itself outside the room", () => {
		expect(classifyLink("x.md", "/other/a.md", POSIX_ROOM)).toEqual(blocked);
	});
});

describe("classifyImage", () => {
	it("local, relative and root-relative", () => {
		expect(classifyImage("img/a.png", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "local",
			absPath: "/home/u/r/docs/guide/img/a.png",
		});
		expect(classifyImage("/assets/a.png?x#y", WIN_FILE, WIN_ROOM)).toEqual({
			kind: "local",
			absPath: "C:\\r\\assets\\a.png",
		});
	});
	it("remote for http/https only", () => {
		expect(classifyImage("https://x.example/a.png", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "remote",
			url: "https://x.example/a.png",
		});
		expect(classifyImage("HTTP://x.example/a.png", POSIX_FILE, POSIX_ROOM).kind).toBe("remote");
	});
	it.each([
		"",
		"data:image/png;base64,AAAA",
		"javascript:alert(1)",
		"file:///etc/passwd",
		"mailto:a@b.example",
		"//evil.example/a.png",
		"../../../a.png",
		"C:\\x.png",
		"%2e%2e/%2e%2e/%2e%2e/a.png",
	])("blocked %j", (s) => {
		expect(classifyImage(s, POSIX_FILE, POSIX_ROOM)).toEqual(blocked);
	});
});

describe("slugify", () => {
	it.each([
		["Hello World", "hello-world"],
		["  Trim Me ", "trim-me"],
		["What's new? (v2)", "whats-new-v2"],
		["snake_case & dash-ed", "snake_case--dash-ed"],
		["Café Ünï 日本語 2", "café-ünï-日本語-2"],
		["", ""],
	])("%j", (i, o) => {
		expect(slugify(i)).toBe(o);
	});
});

describe("fragment colons", () => {
	it("allows a colon inside the fragment", () => {
		expect(classifyLink("./a.md#intro:more", POSIX_FILE, POSIX_ROOM)).toEqual({
			kind: "file",
			absPath: "/home/u/r/docs/guide/a.md",
			slug: "intro:more",
		});
		expect(classifyLink("#a:b", POSIX_FILE, POSIX_ROOM)).toEqual({ kind: "anchor", slug: "a:b" });
	});
	it("still blocks a colon before the fragment", () => {
		expect(classifyLink("javascript:alert(1)#x", POSIX_FILE, POSIX_ROOM)).toEqual(blocked);
		expect(classifyLink("a:b.md#x", POSIX_FILE, POSIX_ROOM)).toEqual(blocked);
	});
});

describe("findAnchorIndex", () => {
	const anchors = ["intro", "intro-1", "intro-2", "hello-world"];
	it("prefers an exact match", () => {
		expect(findAnchorIndex(anchors, "intro-1")).toBe(1);
		expect(findAnchorIndex(anchors, "intro")).toBe(0);
	});
	it("falls back to the slugified form", () => {
		expect(findAnchorIndex(anchors, "Hello World")).toBe(3);
		expect(findAnchorIndex(anchors, "Intro-2")).toBe(2);
	});
	it("returns -1 when nothing matches", () => {
		expect(findAnchorIndex(anchors, "nope")).toBe(-1);
	});
});

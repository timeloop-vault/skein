import { describe, expect, it } from "vitest";
import {
	bodyParts,
	followsAfterScroll,
	groupWindow,
	hasBody,
	isAway,
	isGroupOpen,
	turnsBefore,
} from "./layout.ts";
import type { TranscriptEntry } from "./transcript.ts";
import type { ToolCall } from "./types.ts";

const call = (over: Partial<ToolCall>): ToolCall => ({
	toolCallId: "t",
	title: "",
	kind: "other",
	status: "completed",
	content: [],
	locations: [],
	...over,
});

describe("groupWindow", () => {
	const items = Array.from({ length: 12 }, (_, i) => i);
	it("shows everything up to the elide limit", () => {
		expect(groupWindow(items.slice(0, 8), false)).toEqual({
			head: items.slice(0, 8),
			hidden: 0,
			tail: [],
		});
	});
	it("shows first 3, a count and last 3 past it", () => {
		expect(groupWindow(items, false)).toEqual({ head: [0, 1, 2], hidden: 6, tail: [9, 10, 11] });
	});
	it("shows all when asked", () => {
		expect(groupWindow(items, true).head).toHaveLength(12);
	});
});

describe("bodyParts of a cancelled call", () => {
	it("leaves out the text for the model", () => {
		const text = "The user doesn't want to proceed with this tool use. STOP what you are doing";
		const content = [{ type: "content" as const, content: { type: "text" as const, text } }];
		const c = call({ kind: "execute", status: "failed", content, rawOutput: text });
		expect(hasBody(bodyParts(c, "Bash"))).toBe(false);
		expect(bodyParts({ ...c, rawOutput: "Exit code 1" }, "Bash").texts).toEqual([text]);
	});
});

describe("isGroupOpen", () => {
	it("follows the status until the user toggles", () => {
		expect(isGroupOpen(null, "in_progress")).toBe(true);
		expect(isGroupOpen(null, "pending")).toBe(true);
		expect(isGroupOpen(null, "completed")).toBe(false);
		expect(isGroupOpen(null, "failed")).toBe(false);
		expect(isGroupOpen(false, "in_progress")).toBe(false);
		expect(isGroupOpen(true, "completed")).toBe(true);
	});
});

describe("followsAfterScroll", () => {
	const at = (scrollTop: number, scrollHeight: number) => ({
		scrollTop,
		scrollHeight,
		clientHeight: 500,
	});
	it("keeps following when content grew after our own scroll", () => {
		expect(followsAfterScroll(true, 1290, at(1290, 3459))).toBe(true);
	});
	it("stops when the user scrolls up, also while content grows", () => {
		expect(followsAfterScroll(true, 1290, at(1100, 1790))).toBe(false);
		expect(followsAfterScroll(true, 1290, at(1200, 3459))).toBe(false);
	});
	it("stops when the user scrolls down partway through content that grew", () => {
		expect(followsAfterScroll(true, 1290, at(1500, 3459))).toBe(false);
	});
	it("does not resume on a move down that stops short of the bottom", () => {
		expect(followsAfterScroll(false, 200, at(400, 3459))).toBe(false);
	});
	it("resumes at the bottom, and stays there when content shrinks", () => {
		expect(followsAfterScroll(false, 200, at(2940, 3459))).toBe(true);
		expect(followsAfterScroll(true, 1290, at(700, 1200))).toBe(true);
	});
});

describe("isAway", () => {
	it("is false within the threshold of the bottom", () => {
		expect(isAway(1000, 500, 450)).toBe(false);
		expect(isAway(1000, 400, 450)).toBe(true);
	});
});

describe("turnsBefore", () => {
	it("counts turn separators before each entry", () => {
		const e = (type: "turn" | "replayDivider"): TranscriptEntry =>
			type === "turn"
				? { key: "k", type, stopReason: "end_turn", toolCount: 0 }
				: { key: "k", type };
		expect(turnsBefore([e("turn"), e("turn"), e("replayDivider")])).toEqual([0, 1, 2]);
	});
});

describe("bodyParts", () => {
	it("splits diffs, terminals, text and unknown", () => {
		const parts = bodyParts(
			call({
				content: [
					{ type: "diff", path: "a", newText: "x" },
					{ type: "terminal", terminalId: "term1" },
					{ type: "content", content: { type: "text", text: "hi" } },
					{ type: "unknown", raw: { a: 1 } },
				],
			}),
			"Tool",
		);
		expect(parts.diffs).toHaveLength(1);
		expect(parts.terminals).toEqual(["term1"]);
		expect(parts.texts).toEqual(["hi"]);
		expect(parts.unknown).toEqual([{ a: 1 }]);
		expect(hasBody(parts)).toBe(true);
	});
	it("leaves long text to the row of a tool that shows its own result", () => {
		const long = "x".repeat(300);
		const parts = bodyParts(
			call({ content: [{ type: "content", content: { type: "text", text: long } }] }),
			"Bash",
		);
		expect(hasBody(parts)).toBe(false);
	});
	it("shows a short Bash output on expand, without its fence (real stream)", () => {
		const done = call({
			name: "Bash",
			kind: "execute",
			content: [{ type: "content", content: { type: "text", text: "```console\nhello-938\n```" } }],
		});
		expect(bodyParts(done, "Bash").texts).toEqual(["hello-938"]);
	});
	it("does not show the pre-completion description as Bash output", () => {
		const running = call({
			name: "Bash",
			kind: "execute",
			status: "in_progress",
			content: [{ type: "content", content: { type: "text", text: "Print test string" } }],
		});
		expect(hasBody(bodyParts(running, "Bash"))).toBe(false);
	});
	it("measures what the Bash row measures: stdout + stderr from toolResponse", () => {
		const fenced = "```console\nshort\n```";
		const meta = (stdout: string, stderr: string) => ({
			claudeCode: { toolResponse: { stdout, stderr } },
		});
		const base = {
			name: "Bash",
			kind: "execute" as const,
			content: [{ type: "content" as const, content: { type: "text" as const, text: fenced } }],
		};
		// short text but long combined output: the row shows it, the body does not
		const long = call({ ...base, meta: meta("short", "e".repeat(300)) });
		expect(hasBody(bodyParts(long, "Bash"))).toBe(false);
		// short combined output: the row shows nothing, the body does
		const short = call({ ...base, meta: meta("short", "") });
		expect(bodyParts(short, "Bash").texts).toEqual(["short"]);
	});
	it("skips an empty text, so an empty fence has no body", () => {
		const c = call({
			name: "Bash",
			kind: "execute",
			content: [{ type: "content", content: { type: "text", text: "```console\n\n```" } }],
		});
		expect(hasBody(bodyParts(c, "Bash"))).toBe(false);
	});
	it("shows Grep and Glob text on expand", () => {
		const c = call({ content: [{ type: "content", content: { type: "text", text: "a.ts" } }] });
		expect(bodyParts(c, "Grep").texts).toEqual(["a.ts"]);
		expect(bodyParts(c, "Glob").texts).toEqual(["a.ts"]);
	});
	it("keeps a non-text content block as raw", () => {
		const parts = bodyParts(
			call({
				content: [{ type: "content", content: { type: "image", data: "", mimeType: "image/png" } }],
			}),
			"Tool",
		);
		expect(parts.unknown).toHaveLength(1);
	});
});

import { describe, expect, it } from "vitest";
import { diffLines } from "./diffText.ts";
import { acpPlanToGroups, toolRowInput } from "./toolPayload.ts";
import type { ToolCall } from "./types.ts";

const base = (extra: Partial<ToolCall>): ToolCall => ({
	toolCallId: "t",
	title: "t",
	kind: "other",
	status: "completed",
	content: [],
	locations: [],
	...extra,
});

describe("toolRowInput real Bash stream", () => {
	const meta = {
		claudeCode: { toolResponse: { stdout: "hello-938", stderr: "", interrupted: false } },
	};
	const desc = [
		{ type: "content" as const, content: { type: "text" as const, text: "Print test string" } },
	];
	it("prefers toolResponse stdout/stderr as the result", () => {
		const r = toolRowInput(
			base({
				name: "Bash",
				kind: "execute",
				status: "in_progress",
				rawInput: { command: "echo hello-938" },
				content: desc,
				meta,
			}),
		);
		expect(r.payload.result).toEqual({ stdout: "hello-938", stderr: "" });
	});
	it("does not take the description as the result before completion", () => {
		const r = toolRowInput(
			base({ name: "Bash", kind: "execute", status: "in_progress", content: desc }),
		);
		expect(r.payload.result).toBeUndefined();
	});
	it("falls back to rawOutput", () => {
		const r = toolRowInput(base({ name: "Bash", kind: "execute", rawOutput: "hello-938" }));
		expect(r.payload.result).toBe("hello-938");
	});
	it("strips the console fence from completed content text", () => {
		const r = toolRowInput(
			base({
				name: "Bash",
				kind: "execute",
				content: [
					{ type: "content", content: { type: "text", text: "```console\nhello-938\n```" } },
				],
			}),
		);
		expect(r.payload.result).toBe("hello-938");
	});
	it("maps a Write with a create diff as a patch", () => {
		const r = toolRowInput(
			base({
				name: "Write",
				kind: "edit",
				content: [{ type: "diff", path: "/a/b.txt", newText: "hi\n" }],
				rawOutput: "File created successfully at: /a/b.txt",
			}),
		);
		expect(r.kind).toBe("patch");
		expect(r.payload.files).toEqual(["/a/b.txt"]);
	});
});

describe("toolRowInput", () => {
	it("maps Bash with a string result", () => {
		const r = toolRowInput(
			base({ name: "Bash", kind: "execute", rawInput: { command: "ls" }, rawOutput: "a\nb" }),
		);
		expect(r.kind).toBe("tool_call");
		expect(r.payload).toMatchObject({
			tool: "Bash",
			input: { command: "ls" },
			result: "a\nb",
			is_error: false,
		});
	});

	it("derives the name from _meta, then from the kind, and reads content text", () => {
		const meta = { claudeCode: { toolName: "Read" } };
		expect(toolRowInput(base({ meta })).payload.tool).toBe("Read");
		const r = toolRowInput(
			base({
				kind: "read",
				content: [{ type: "content", content: { type: "text", text: "body" } }],
			}),
		);
		expect(r.payload).toMatchObject({ tool: "Read", result: "body" });
		expect(r.payload.files).toBeUndefined();
	});

	it("keeps an object result as is", () => {
		const r = toolRowInput(base({ name: "Bash", rawOutput: { stdout: "o", stderr: "" } }));
		expect(r.payload.result).toEqual({ stdout: "o", stderr: "" });
	});

	it("maps Edit to a patch with files and counts from the diff", () => {
		const r = toolRowInput(
			base({
				name: "Edit",
				kind: "edit",
				rawInput: { file_path: "/w/a.ts" },
				content: [{ type: "diff", path: "/w/a.ts", oldText: "a\nb\n", newText: "a\nc\nd\n" }],
			}),
		);
		expect(r.kind).toBe("patch");
		expect(r.payload.files).toEqual(["/w/a.ts"]);
		expect(r.payload.patch_info).toEqual({ additions: 2, deletions: 1 });
	});

	it("treats any call with a diff as a patch, and TodoWrite as a plan change", () => {
		expect(
			toolRowInput(base({ name: "Weird", content: [{ type: "diff", path: "p", newText: "x" }] }))
				.kind,
		).toBe("patch");
		expect(toolRowInput(base({ name: "TodoWrite" })).kind).toBe("plan_change");
	});

	it("flags a failed call and carries the error text", () => {
		const r = toolRowInput(base({ name: "Bash", status: "failed", rawOutput: "boom" }));
		expect(r.payload).toMatchObject({ is_error: true, error: "boom" });
	});
});

describe("diffLines", () => {
	it("diffs with context and line numbers", () => {
		expect(diffLines("a\nb\nc", "a\nB\nc")).toEqual([
			{ kind: "context", content: "a", oldLineno: 1, newLineno: 1 },
			{ kind: "delete", content: "b", oldLineno: 2 },
			{ kind: "add", content: "B", newLineno: 2 },
			{ kind: "context", content: "c", oldLineno: 3, newLineno: 3 },
		]);
	});

	it("treats an undefined old text as a new file", () => {
		expect(diffLines(undefined, "x\ny\n").map((l) => l.kind)).toEqual(["add", "add"]);
	});

	it("handles insertions in the middle via LCS", () => {
		const kinds = diffLines("a\nb\nc\nd", "a\nx\nb\nd\ne").map((l) => l.kind);
		expect(kinds).toEqual(["context", "add", "context", "delete", "context", "add"]);
	});

	it("falls back to delete-all, add-all past the cap", () => {
		const big = (p: string) => Array.from({ length: 2100 }, (_, i) => `${p}${i}`).join("\n");
		const lines = diffLines(big("a"), big("b"));
		expect(lines).toHaveLength(4200);
		expect(lines[0]?.kind).toBe("delete");
		expect(lines[2100]?.kind).toBe("add");
	});
});

describe("acpPlanToGroups", () => {
	it("maps status and priority", () => {
		const [g] = acpPlanToGroups(
			[
				{ content: "a", priority: "high", status: "pending" },
				{ content: "b", priority: "medium", status: "in_progress" },
				{ content: "c", priority: "low", status: "completed" },
			],
			"h1",
		);
		expect(g?.harnessId).toBe("h1");
		expect(g?.items.map((i) => [i.status, i.priority])).toEqual([
			["next", "high"],
			["now", "med"],
			["done", undefined],
		]);
		expect(acpPlanToGroups([], "h1")).toEqual([]);
	});
});

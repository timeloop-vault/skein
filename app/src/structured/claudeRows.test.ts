import { describe, expect, it } from "vitest";
import { isFillerReply, isInterruptMarker, stoppedByUser } from "./claudeRows.ts";
import { toolRowInput } from "./toolPayload.ts";
import type { ToolCall } from "./types.ts";

// As sent by Claude Code 2.1.358 through claude-agent-acp 0.117.0.
const REJECTED =
	"The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file).";
const STOPPED = `${REJECTED} STOP what you are doing and wait for the user to tell you how to proceed. Correction to the text above: this call was stopped while running, not refused before it ran.`;

const bash = (over: Partial<ToolCall>): ToolCall => ({
	toolCallId: "t",
	title: "sleep 60",
	name: "Bash",
	kind: "execute",
	status: "failed",
	content: [],
	locations: [],
	rawInput: { command: "sleep 60" },
	meta: { claudeCode: { toolName: "Bash" } },
	...over,
});
const live = (nonExecutionKind: string) => ({ claudeCode: { toolName: "Bash", nonExecutionKind } });

describe("isInterruptMarker", () => {
	it("matches both forms as the whole message", () => {
		expect(isInterruptMarker("[Request interrupted by user]")).toBe(true);
		expect(isInterruptMarker(" [Request interrupted by user for tool use]\n")).toBe(true);
	});
	it("leaves a message that quotes the marker alone", () => {
		expect(isInterruptMarker("why did I see [Request interrupted by user]?")).toBe(false);
	});
});

describe("isFillerReply", () => {
	it("matches Claude Code's own row, not the model's", () => {
		expect(isFillerReply("No response requested.", "3829e016-e2d6-4190")).toBe(true);
		expect(isFillerReply("No response requested.", "msg_011CiSgq")).toBe(false);
		expect(isFillerReply("No response requested.", undefined)).toBe(false);
		expect(isFillerReply("No response requested. Bye", "3829e016-e2d6-4190")).toBe(false);
	});
});

describe("stoppedByUser", () => {
	it("reads the adapter's kind on a live call", () => {
		expect(stoppedByUser(bash({ meta: live("user-rejected") }))).toBe("cancelled");
		expect(stoppedByUser(bash({ meta: live("interrupted") }))).toBe("cancelled");
		expect(stoppedByUser(bash({ meta: live("permission-rule"), rawOutput: STOPPED }))).toBeNull();
	});
	it("falls back to the text on a replayed call", () => {
		expect(stoppedByUser(bash({ rawOutput: STOPPED }))).toBe("cancelled");
	});
	it("reads a dialog answered No as refused, live and replayed", () => {
		const rawOutput = "User refused permission to run tool";
		expect(stoppedByUser(bash({ rawOutput }))).toBe("refused");
		expect(stoppedByUser(bash({ rawOutput, meta: live("permission-rule") }))).toBe("refused");
	});
	it("a call blocked by a permission rule keeps its message", () => {
		const rawOutput = "Permission to use Bash has been denied.";
		expect(stoppedByUser(bash({ rawOutput, meta: live("permission-rule") }))).toBeNull();
	});
	it("keeps a rejection that carries the user's own words", () => {
		const said = `${REJECTED} To tell you how to proceed, the user said:\nuse rg`;
		expect(stoppedByUser(bash({ rawOutput: said }))).toBeNull();
	});
	it("is null for a command that failed or completed, whatever it printed", () => {
		expect(stoppedByUser(bash({ rawOutput: `Exit code 1\n${STOPPED}` }))).toBeNull();
		expect(stoppedByUser(bash({ status: "completed", rawOutput: STOPPED }))).toBeNull();
	});
});

describe("toolRowInput of a cancelled call", () => {
	it("is no error and has no output", () => {
		const { payload } = toolRowInput(bash({ rawOutput: STOPPED }));
		expect(payload).toEqual({ tool: "Bash", input: { command: "sleep 60" }, is_error: false });
	});
	it("a cancelled question is not a row that says the user chose", () => {
		const content = [
			{ type: "content" as const, content: { type: "text" as const, text: STOPPED } },
		];
		const { payload } = toolRowInput(
			bash({ name: "AskUserQuestion", kind: "other", content, rawOutput: STOPPED }),
		);
		expect(payload.is_error).toBe(true);
		expect(payload).not.toHaveProperty("error");
		expect(payload).not.toHaveProperty("result");
	});
	it("a failed command keeps both", () => {
		const { payload } = toolRowInput(bash({ rawOutput: "Exit code 3\nls: no" }));
		expect(payload).toMatchObject({ is_error: true, result: "Exit code 3\nls: no" });
	});
});

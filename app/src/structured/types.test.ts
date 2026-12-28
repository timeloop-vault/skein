// Golden JSON copied from the Rust tests (harness_update/tests.rs,
// request/structured_tests.rs), assigned with `satisfies` so tsc fails on drift.

import { describe, expect, it } from "vitest";
import type {
	HarnessUpdate,
	PendingDialog,
	PendingQuestion,
	PermissionAnswer,
	QuestionAnswer,
	StructuredStreamItem,
} from "./types.ts";

const toolCall = {
	sessionUpdate: "tool_call",
	toolCallId: "t1",
	title: "Edit a.rs",
	name: "Edit",
	kind: "edit",
	status: "in_progress",
	content: [{ type: "diff", path: "/a.rs", newText: "x" }],
	locations: [{ path: "/a.rs", line: 3 }],
	rawInput: { k: 1 },
	parentToolCallId: "p1",
	meta: { claudeCode: { toolName: "Edit" } },
} satisfies HarnessUpdate;

const chunk = {
	sessionUpdate: "agent_message_chunk",
	content: { type: "text", text: "hi" },
	messageId: "m1",
} satisfies HarnessUpdate;

const toolUpdate = {
	sessionUpdate: "tool_call_update",
	toolCallId: "t1",
	status: "completed",
	content: [{ type: "content", content: { type: "text", text: "out" } }],
} satisfies HarnessUpdate;

const plan = {
	sessionUpdate: "plan",
	entries: [{ content: "do", priority: "high", status: "in_progress" }],
} satisfies HarnessUpdate;

const usage = {
	sessionUpdate: "usage_update",
	used: 10,
	size: 200,
	cost: { amount: 0.5, currency: "USD" },
} satisfies HarnessUpdate;

const configOptions = {
	sessionUpdate: "config_option_update",
	configOptions: [
		{
			id: "mode",
			name: "Mode",
			description: "Permission mode",
			category: "mode",
			currentValue: "default",
			options: [
				{ value: "default", name: "Default", description: "Ask" },
				{ value: "plan", name: "Plan" },
			],
		},
		{ id: "model", name: "Model", currentValue: "opus", options: [] },
	],
} satisfies HarnessUpdate;

const dialog = {
	requestId: 3,
	toolCallId: "tc",
	title: "Run ls",
	toolName: "Bash",
	agentId: "abc",
	agentType: "explore",
	openedAtMs: 1_700_000_000_000,
	options: [{ optionId: "allow", name: "Allow", kind: "allow_once" }],
} satisfies PendingDialog;

const minimalDialog = {
	requestId: "r-1",
	toolCallId: "tc",
	openedAtMs: 5,
	options: [],
} satisfies PendingDialog;

const answers = [
	{ outcome: "selected", optionId: "allow" },
	{ outcome: "cancelled" },
] satisfies PermissionAnswer[];

const pendingQuestion = {
	id: "q_0123456789abcdef0123456789abcdef",
	harnessId: "h",
	roomId: "r",
	toolCallId: "tc",
	agentId: "a1",
	agentType: "Explore",
	openedAtMs: 5,
	questions: [
		{
			header: "Auth",
			question: "Which?",
			multiSelect: true,
			options: [{ label: "a", description: "d", preview: "p" }, { label: "b" }],
		},
	],
} satisfies PendingQuestion;

const questionAnswers = [
	{ outcome: "answered", answers: [{ selected: ["a"], text: "n" }, { selected: [] }] },
	{ outcome: "declined" },
] satisfies QuestionAnswer[];

const items = [
	{ kind: "attached", sessionId: null, running: true, truncated: false },
	{ kind: "started", seq: 1, sessionId: "s" },
	{ kind: "update", seq: 2, update: toolCall },
	{ kind: "ended", seq: 3, reason: "exit" },
	{ kind: "live" },
] satisfies StructuredStreamItem[];

describe("structured wire types", () => {
	it("compile against the Rust golden literals", () => {
		expect([chunk, toolUpdate, plan, usage, configOptions].length).toBe(5);
		expect([dialog, minimalDialog].length).toBe(2);
		expect(answers.length).toBe(2);
		expect([pendingQuestion, ...questionAnswers].length).toBe(3);
		expect(items.map((i) => i.kind)).toEqual(["attached", "started", "update", "ended", "live"]);
	});
});

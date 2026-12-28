import { describe, expect, it } from "vitest";
import { applyItem, initialTranscript, type TranscriptState } from "./transcript.ts";
import { FORM_MESSAGE_LIMIT, formDeclinedText } from "./transcriptDialogs.ts";
import type { HarnessUpdate, PendingQuestion } from "./types.ts";

let seq = 0;
const run = (updates: HarnessUpdate[], start = initialTranscript()): TranscriptState =>
	updates.reduce((s, update) => applyItem(s, { kind: "update", seq: ++seq, update }, 1000), start);

const question = (id: string): PendingQuestion => ({
	id,
	harnessId: "h",
	roomId: "r",
	toolCallId: "t",
	openedAtMs: 1,
	questions: [{ question: "Which?", multiSelect: false, options: [{ label: "a" }] }],
});

const NOTICE = "Skein declined a form request it cannot show.";

describe("question rows", () => {
	it("records a question and resolves it by id, keeping the outcome", () => {
		const s = run([
			{ sessionUpdate: "question_request", question: question("q1") },
			{ sessionUpdate: "question_request", question: question("q2") },
		]);
		const r = run([{ sessionUpdate: "question_resolved", id: "q1", outcome: "declined" }], s);
		expect(r.entries).toMatchObject([
			{ type: "question", id: "q1", outcome: "declined" },
			{ type: "question", id: "q2", outcome: null },
		]);
	});

	it("does not resolve a permission dialog", () => {
		const dialog = { requestId: "q1", toolCallId: "t", openedAtMs: 1, options: [] };
		const s = run([
			{ sessionUpdate: "permission_request", dialog },
			{ sessionUpdate: "question_resolved", id: "q1", outcome: "withdrawn" },
		]);
		expect(s.entries).toMatchObject([{ type: "permission", resolved: false }]);
	});
});

describe("declined forms", () => {
	it("adds a notice row holding the form's message", () => {
		const s = run([{ sessionUpdate: "form_declined", message: "**Retry?**" }]);
		expect(s.entries).toMatchObject([{ type: "formDeclined", message: "**Retry?**" }]);
		expect(formDeclinedText("**Retry?**")).toBe(`${NOTICE} **Retry?**`);
	});

	it("is one line, and only the notice for an empty message", () => {
		expect(formDeclinedText(" a\n\n b ")).toBe(`${NOTICE} a b`);
		expect(formDeclinedText("  ")).toBe(NOTICE);
	});

	it("truncates a long message without splitting a character", () => {
		const fits = "x".repeat(FORM_MESSAGE_LIMIT);
		expect(formDeclinedText(fits)).toBe(`${NOTICE} ${fits}`);
		const head = "x".repeat(FORM_MESSAGE_LIMIT - 1);
		expect(formDeclinedText(`${head}\u{1F600}tail`)).toBe(`${NOTICE} ${head}\u{1F600}…`);
	});
});

describe("unknown updates", () => {
	it("still get their own row", () => {
		const s = run([{ sessionUpdate: "unknown", tag: "zzz", raw: null }]);
		expect(s.entries).toMatchObject([{ type: "unknown", tag: "zzz" }]);
	});
});

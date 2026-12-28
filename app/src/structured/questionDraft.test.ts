import { describe, expect, it } from "vitest";
import { asDaemonId, harnessKey } from "../daemonKeys.ts";
import {
	allAnswered,
	DRAFT_LIMIT,
	draftFor,
	draftKey,
	emptyDraft,
	errorSentence,
	isClosedError,
	pruneDrafts,
	removeDraft,
	saveDraft,
	setText,
	stepAnswered,
	toggleOption,
	toReplies,
} from "./questionDraft.ts";
import type { PendingQuestion } from "./types.ts";

const call = (id = "q1"): PendingQuestion => ({
	id,
	harnessId: "h",
	roomId: "r",
	toolCallId: "t1",
	openedAtMs: 0,
	questions: [
		{ question: "one?", multiSelect: false, options: [{ label: "a" }, { label: "b" }] },
		{ question: "many?", multiSelect: true, options: [{ label: "x" }, { label: "y" }] },
		{ question: "free?", multiSelect: false, options: [] },
	],
});

const harness = (id: string) => harnessKey(asDaemonId("d"), id);

describe("draft edits", () => {
	it("starts at the first step with nothing answered", () => {
		const d = emptyDraft(call());
		expect(d.step).toBe(0);
		expect(d.steps).toHaveLength(3);
		expect(stepAnswered(d, 0)).toBe(false);
		expect(allAnswered(d)).toBe(false);
	});

	it("replaces a single choice", () => {
		const d = toggleOption(toggleOption(emptyDraft(call()), 0, "a"), 0, "b");
		expect(d.steps[0]?.selected).toEqual(["b"]);
	});

	it("clears a single choice picked again, keeping the text", () => {
		const d = setText(toggleOption(emptyDraft(call()), 0, "a"), 0, "mine");
		const cleared = toggleOption(d, 0, "a");
		expect(cleared.steps[0]).toMatchObject({ selected: [], text: "mine" });
		expect(toReplies(cleared, call())[0]).toEqual({ selected: [], text: "mine" });
		expect(toggleOption(cleared, 0, "a").steps[0]?.selected).toEqual(["a"]);
	});

	it("toggles a multi-select", () => {
		const both = toggleOption(toggleOption(emptyDraft(call()), 1, "x"), 1, "y");
		expect(both.steps[1]?.selected).toEqual(["x", "y"]);
		expect(toggleOption(both, 1, "x").steps[1]?.selected).toEqual(["y"]);
	});

	it("does not change the draft it was given, or the other steps", () => {
		const before = emptyDraft(call());
		const after = setText(toggleOption(before, 0, "a"), 1, "note");
		expect(before).toEqual(emptyDraft(call()));
		expect(after.steps[2]).toEqual(before.steps[2]);
	});

	it("counts non-blank text as an answer, blank text not", () => {
		const d = emptyDraft(call());
		expect(stepAnswered(setText(d, 0, "  \n"), 0)).toBe(false);
		expect(stepAnswered(setText(d, 0, "hi"), 0)).toBe(true);
		expect(stepAnswered(d, 9)).toBe(false);
	});

	it("needs every question answered before submit", () => {
		let d = toggleOption(emptyDraft(call()), 0, "a");
		d = toggleOption(d, 1, "x");
		expect(allAnswered(d)).toBe(false);
		expect(allAnswered(setText(d, 2, "typed"))).toBe(true);
		expect(allAnswered(toggleOption(setText(d, 2, "typed"), 1, "x"))).toBe(false);
	});
});

describe("toReplies", () => {
	it("gives one reply per question in order, labels in the offered order", () => {
		let d = toggleOption(emptyDraft(call()), 0, "b");
		d = toggleOption(toggleOption(d, 1, "y"), 1, "x");
		d = setText(d, 2, "  typed  ");
		expect(toReplies(d, call())).toEqual([
			{ selected: ["b"] },
			{ selected: ["x", "y"] },
			{ selected: [], text: "  typed  " },
		]);
	});

	it("keeps a note beside a choice and omits blank text", () => {
		let d = setText(toggleOption(emptyDraft(call()), 0, "a"), 0, "why");
		d = setText(toggleOption(d, 1, "x"), 1, "   ");
		expect(toReplies(d, call()).slice(0, 2)).toEqual([
			{ selected: ["a"], text: "why" },
			{ selected: ["x"] },
		]);
	});
});

describe("kept drafts", () => {
	it("keys by harness and question id", () => {
		expect(draftKey(harness("h"), "q1")).not.toBe(draftKey(harness("h"), "q2"));
		expect(draftKey(harness("h"), "q1")).not.toBe(draftKey(harness("i"), "q1"));
	});

	it("returns what was saved until it is removed", () => {
		const h = harness("keep");
		saveDraft(h, "q1", { ...emptyDraft(call()), step: 2 });
		expect(draftFor(h, call()).step).toBe(2);
		removeDraft(h, "q1");
		expect(draftFor(h, call()).step).toBe(0);
	});

	it("prunes only this harness's calls that are no longer open", () => {
		const h = harness("prune");
		const other = harness("prune2");
		for (const [who, id] of [
			[h, "q1"],
			[h, "q2"],
			[other, "q1"],
		] as const) {
			saveDraft(who, id, { ...emptyDraft(call(id)), step: 1 });
		}
		pruneDrafts(h, [call("q2")]);
		expect(draftFor(h, call("q1")).step).toBe(0);
		expect(draftFor(h, call("q2")).step).toBe(1);
		expect(draftFor(other, call("q1")).step).toBe(1);
	});

	it("drops the least recently written beyond the cap", () => {
		const h = harness("cap");
		const save = (n: number) => saveDraft(h, `q${n}`, { ...emptyDraft(call(`q${n}`)), step: 1 });
		for (let id = 0; id < DRAFT_LIMIT; id++) save(id);
		save(0);
		save(DRAFT_LIMIT);
		expect(draftFor(h, call("q0")).step).toBe(1);
		expect(draftFor(h, call("q1")).step).toBe(0);
		expect(draftFor(h, call(`q${DRAFT_LIMIT}`)).step).toBe(1);
	});
});

describe("errors", () => {
	it("shows the sentence without the code", () => {
		expect(errorSentence("invalid_answer: Too long: 1.")).toBe("Too long: 1.");
		expect(errorSentence(new Error("send_failed: No."))).toBe("No.");
		expect(errorSentence("The daemon is gone.")).toBe("The daemon is gone.");
	});

	it("knows a question that is already closed", () => {
		expect(isClosedError("already_answered: x")).toBe(true);
		expect(isClosedError(new Error("unknown_request: x"))).toBe(true);
		expect(isClosedError("unknown_harness: x")).toBe(false);
		expect(isClosedError("not_running: x")).toBe(false);
	});
});

import { describe, expect, it } from "vitest";
import { type HeldEvent, type HeldState, reduceHeld, shouldSend } from "./heldPrompt.ts";
import { SESSION_ENDED } from "./transcript.ts";

const draft = (text: string): HeldState => ({ kind: "draft", text });
const fold = (s: HeldState, ...events: HeldEvent[]) => events.reduce(reduceHeld, s);

describe("heldPrompt", () => {
	it("submits straight away when idle", () => {
		const next = reduceHeld(draft("hi"), { type: "submit", turnActive: false });
		expect(next).toEqual({ kind: "sending", text: "hi" });
		expect(shouldSend(draft("hi"), next)).toBe(true);
		expect(shouldSend(next, next)).toBe(false);
	});

	it("ignores empty submits", () => {
		const s = draft("  ");
		expect(reduceHeld(s, { type: "submit", turnActive: false })).toBe(s);
	});

	it("queues during a turn and sends at its end", () => {
		const q = fold(draft("later"), { type: "submit", turnActive: true });
		expect(q).toEqual({ kind: "queued", text: "later" });
		const s = reduceHeld(q, { type: "turnEnded", stopReason: "end_turn" });
		expect(s).toEqual({ kind: "sending", text: "later" });
		expect(fold(s, { type: "sendResult", ok: true })).toEqual(draft(""));
	});

	it("a cancelled turn returns the queued text to the draft", () => {
		const q = fold(
			draft("x"),
			{ type: "submit", turnActive: true },
			{ type: "turnEnded", stopReason: "cancelled" },
		);
		expect(q).toEqual(draft("x"));
	});

	it("unqueue returns to draft, edits only apply to a draft", () => {
		const q = fold(draft("x"), { type: "submit", turnActive: true });
		expect(reduceHeld(q, { type: "edit", text: "y" })).toBe(q);
		expect(reduceHeld(q, { type: "unqueue" })).toEqual(draft("x"));
	});

	it("a refusal stays queued with a note and phaseSafe retries it", () => {
		let s = fold(
			draft("x"),
			{ type: "submit", turnActive: true },
			{ type: "turnEnded", stopReason: "end_turn" },
		);
		s = reduceHeld(s, { type: "sendResult", ok: false, reason: "not at a safe stopping point" });
		expect(s).toEqual({ kind: "queued", text: "x", error: "not at a safe stopping point" });
		expect(reduceHeld(s, { type: "turnEnded", stopReason: "end_turn" })).toEqual({
			kind: "sending",
			text: "x",
		});
		const retry = reduceHeld(s, { type: "phaseSafe" });
		expect(retry).toEqual({ kind: "sending", text: "x" });
		expect(shouldSend(s, retry)).toBe(true);
	});

	it("phaseSafe does not release a queued message whose turn is still running", () => {
		const q = fold(draft("x"), { type: "submit", turnActive: true });
		expect(reduceHeld(q, { type: "phaseSafe" })).toBe(q);
	});

	it("a session that ended mid-turn returns the queued text to the draft", () => {
		const q = fold(draft("x"), { type: "submit", turnActive: true });
		expect(reduceHeld(q, { type: "turnEnded", stopReason: SESSION_ENDED })).toEqual(draft("x"));
	});

	it("keeps the text when it cannot be sent (no session)", () => {
		const s = draft("hello");
		expect(reduceHeld(s, { type: "submit", turnActive: false, canSend: false })).toBe(s);
		expect(reduceHeld(s, { type: "submit", turnActive: true, canSend: false })).toBe(s);
	});

	it("a refused send keeps the text queued with the reason", () => {
		const sending = fold(draft("hello"), { type: "submit", turnActive: false });
		expect(fold(sending, { type: "sendResult", ok: false, reason: "no session" })).toEqual({
			kind: "queued",
			text: "hello",
			error: "no session",
		});
	});

	it("a session end leaves a typed draft alone, also after a late result", () => {
		const s = draft("typed");
		expect(reduceHeld(s, { type: "sessionEnded" })).toBe(s);
		expect(reduceHeld(s, { type: "sendResult", ok: false, reason: "no session" })).toBe(s);
		expect(reduceHeld(s, { type: "sendResult", ok: true })).toBe(s);
	});

	it("a send that succeeds although the session then ended empties the box", () => {
		const s = fold(draft("x"), { type: "submit", turnActive: false }, { type: "sessionEnded" });
		expect(s).toEqual({ kind: "sending", text: "x", sessionOver: true });
		expect(reduceHeld(s, { type: "sendResult", ok: true })).toEqual(draft(""));
	});

	it("a failed turn in a live session still sends, and a refusal is retried", () => {
		const sending = fold(
			draft("x"),
			{ type: "submit", turnActive: true },
			{ type: "turnEnded", stopReason: "error" },
		);
		expect(sending).toEqual({ kind: "sending", text: "x" });
		const refused = reduceHeld(sending, { type: "sendResult", ok: false, reason: "busy" });
		expect(refused).toEqual({ kind: "queued", text: "x", error: "busy" });
		expect(reduceHeld(refused, { type: "phaseSafe" })).toEqual({ kind: "sending", text: "x" });
	});
});

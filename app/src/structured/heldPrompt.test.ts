import { describe, expect, it } from "vitest";
import {
	canSubmit,
	emptyHeld,
	type HeldEvent,
	type HeldState,
	hasContent,
	preparingCount,
	reduceHeld,
	shouldSend,
} from "./heldPrompt.ts";
import type { PromptImage } from "./promptImages.ts";
import { SESSION_ENDED } from "./transcript.ts";

const draft = (text: string, images: PromptImage[] = []): HeldState => ({
	kind: "draft",
	text,
	images,
});
const fold = (s: HeldState, ...events: HeldEvent[]) => events.reduce(reduceHeld, s);

describe("heldPrompt", () => {
	it("submits straight away when idle", () => {
		const next = reduceHeld(draft("hi"), { type: "submit", turnActive: false });
		expect(next).toEqual({ kind: "sending", text: "hi", images: [] });
		expect(shouldSend(draft("hi"), next)).toBe(true);
		expect(shouldSend(next, next)).toBe(false);
	});

	it("ignores empty submits", () => {
		const s = draft("  ");
		expect(reduceHeld(s, { type: "submit", turnActive: false })).toBe(s);
	});

	it("queues during a turn and sends at its end", () => {
		const q = fold(draft("later"), { type: "submit", turnActive: true });
		expect(q).toEqual({ kind: "queued", text: "later", images: [] });
		const s = reduceHeld(q, { type: "turnEnded", stopReason: "end_turn" });
		expect(s).toEqual({ kind: "sending", text: "later", images: [] });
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
		expect(s).toEqual({
			kind: "queued",
			text: "x",
			images: [],
			error: "not at a safe stopping point",
		});
		expect(reduceHeld(s, { type: "turnEnded", stopReason: "end_turn" })).toEqual({
			kind: "sending",
			text: "x",
			images: [],
		});
		const retry = reduceHeld(s, { type: "phaseSafe" });
		expect(retry).toEqual({ kind: "sending", text: "x", images: [] });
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
			images: [],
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
		expect(s).toEqual({ kind: "sending", text: "x", images: [], sessionOver: true });
		expect(reduceHeld(s, { type: "sendResult", ok: true })).toEqual(draft(""));
	});

	it("a failed turn in a live session still sends, and a refusal is retried", () => {
		const sending = fold(
			draft("x"),
			{ type: "submit", turnActive: true },
			{ type: "turnEnded", stopReason: "error" },
		);
		expect(sending).toEqual({ kind: "sending", text: "x", images: [] });
		const refused = reduceHeld(sending, { type: "sendResult", ok: false, reason: "busy" });
		expect(refused).toEqual({ kind: "queued", text: "x", images: [], error: "busy" });
		expect(reduceHeld(refused, { type: "phaseSafe" })).toEqual({
			kind: "sending",
			text: "x",
			images: [],
		});
	});
});

const image = (id: string): PromptImage => ({
	id,
	mimeType: "image/png",
	data: "AAAA",
	width: 1,
	height: 1,
	size: 3,
});

describe("heldPrompt images", () => {
	const a = image("a");
	const b = image("b");
	const add = (i: PromptImage): HeldEvent => ({ type: "addImage", image: i });
	const idle: HeldEvent = { type: "submit", turnActive: false };
	const busy: HeldEvent = { type: "submit", turnActive: true };
	const refusal: HeldEvent = { type: "sendResult", ok: false, reason: "busy" };

	it("adds, keeps through an edit, and removes by id", () => {
		const s = fold(emptyHeld, add(a), add(b), { type: "edit", text: "x" });
		expect(s).toEqual(draft("x", [a, b]));
		expect(reduceHeld(s, { type: "removeImage", id: "a" })).toEqual(draft("x", [b]));
		expect(reduceHeld(s, { type: "removeImage", id: "none" })).toBe(s);
	});

	it("takes at most five", () => {
		const full = fold(emptyHeld, ...["1", "2", "3", "4", "5"].map((id) => add(image(id))));
		expect(full.images).toHaveLength(5);
		expect(reduceHeld(full, add(a))).toBe(full);
	});

	it("changes images only in a draft", () => {
		for (const s of [fold(draft("x", [a]), busy), fold(draft("x", [a]), idle)]) {
			expect(reduceHeld(s, add(b))).toBe(s);
			expect(reduceHeld(s, { type: "removeImage", id: "a" })).toBe(s);
		}
	});

	it("sends a message of images alone", () => {
		expect(hasContent(draft("", [a]))).toBe(true);
		expect(fold(draft("", [a]), idle)).toEqual({ kind: "sending", text: "", images: [a] });
		expect(fold(draft("", [a]), busy)).toEqual({ kind: "queued", text: "", images: [a] });
	});

	it("returns the images with the text on every way back to the draft", () => {
		const queued = fold(draft("x", [a]), busy);
		const sending = fold(draft("x", [a]), idle);
		const back = draft("x", [a]);
		expect(fold(queued, { type: "unqueue" })).toEqual(back);
		expect(fold(queued, { type: "turnEnded", stopReason: "cancelled" })).toEqual(back);
		expect(fold(queued, { type: "turnEnded", stopReason: SESSION_ENDED })).toEqual(back);
		expect(fold(queued, { type: "sessionEnded" })).toEqual(back);
		expect(fold(sending, { type: "sessionEnded" }, refusal)).toEqual(back);
		expect(fold(sending, refusal, { type: "unqueue" })).toEqual(back);
		expect(fold(sending, refusal, { type: "phaseSafe" })).toEqual(sending);
	});

	it("empties both on an accepted send", () => {
		expect(fold(draft("x", [a]), idle, { type: "sendResult", ok: true })).toEqual(emptyHeld);
	});
});

describe("heldPrompt images being prepared", () => {
	const start: HeldEvent = { type: "prepareStarted" };
	const end: HeldEvent = { type: "prepareEnded" };
	const idle: HeldEvent = { type: "submit", turnActive: false };
	const busy: HeldEvent = { type: "submit", turnActive: true };

	it("blocks submit until every image has ended", () => {
		const s = fold(draft("x"), start, start);
		expect(canSubmit(s)).toBe(false);
		expect(reduceHeld(s, idle)).toBe(s);
		expect(reduceHeld(s, busy)).toBe(s);
		const one = fold(s, end);
		expect(reduceHeld(one, idle)).toBe(one);
		const none = fold(one, end);
		expect(none).toEqual(draft("x"));
		expect(canSubmit(none)).toBe(true);
	});

	it("survives an edit and a removal", () => {
		const a = image("a");
		const s = fold(draft("", [a]), start, { type: "edit", text: "y" });
		expect(preparingCount(fold(s, { type: "removeImage", id: "a" }))).toBe(1);
	});

	it("counts toward the limit of five", () => {
		const s = fold(draft("", [image("1"), image("2"), image("3")]), start, start);
		expect(reduceHeld(s, start)).toBe(s);
	});
});

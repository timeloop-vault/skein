import { describe, expect, it } from "vitest";
import {
	type HeldEvent,
	type HeldState,
	reduceHeld,
	returnNotice,
	shouldSend,
	streamEvents,
} from "./heldPrompt.ts";
import { turnEnd } from "./promptLogic.ts";
import {
	applyItem,
	childrenOf,
	initialTranscript,
	openPermissions,
	SESSION_ENDED,
	type TranscriptState,
} from "./transcript.ts";
import type { HarnessUpdate, StructuredStreamItem } from "./types.ts";

let seq = 0;
const upd = (update: HarnessUpdate): StructuredStreamItem => ({
	kind: "update",
	seq: ++seq,
	update,
});
const text = (t: string, extra: object = {}): { content: { type: "text"; text: string } } => ({
	content: { type: "text", text: t },
	...extra,
});
const attached = (truncated = false): StructuredStreamItem => ({
	kind: "attached",
	sessionId: "s1",
	running: true,
	truncated,
});
const call = (id: string, extra: object = {}): HarnessUpdate =>
	({
		sessionUpdate: "tool_call",
		toolCallId: id,
		title: id,
		kind: "read",
		status: "pending",
		content: [],
		locations: [],
		...extra,
	}) as HarnessUpdate;

function run(
	items: StructuredStreamItem[],
	start = initialTranscript(),
	t0 = 1000,
): TranscriptState {
	let s = start;
	let t = t0;
	for (const i of items) {
		t += 100;
		s = applyItem(s, i, t);
	}
	return s;
}
const types = (s: TranscriptState) => s.entries.map((e) => e.type);

describe("reset and replay", () => {
	it("attached resets and shows a truncated notice first", () => {
		const s0 = run([attached(), upd({ sessionUpdate: "user_message_chunk", ...text("x") })]);
		const s = run([attached(true)], s0);
		expect(types(s)).toEqual(["truncated"]);
		expect(s.phase).toBe("replaying");
		expect(s.sessionId).toBe("s1");
	});

	it("replayed items have no timestamps, live ones do, with a divider between", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "agent_message_chunk", ...text("old") }),
			{ kind: "live" },
			upd({ sessionUpdate: "agent_message_chunk", ...text("new", { messageId: "m2" }) }),
		]);
		expect(types(s)).toEqual(["agent", "replayDivider", "agent"]);
		expect(s.entries[0]?.atMs).toBeUndefined();
		expect(s.entries[2]?.atMs).toBeDefined();
		expect(s.phase).toBe("live");
	});

	it("no divider when nothing was replayed", () => {
		expect(types(run([attached(), { kind: "live" }]))).toEqual([]);
		expect(types(run([attached(true), { kind: "live" }]))).toEqual(["truncated"]);
	});

	it("a live started resets content and flags a restart; the first one does not", () => {
		const first = run([
			{ kind: "attached", sessionId: null, running: false, truncated: false },
			{ kind: "live" },
			{ kind: "started", seq: 1, sessionId: "a" },
		]);
		expect(first.restarted).toBe(false);
		const s = run(
			[
				upd({ sessionUpdate: "agent_message_chunk", ...text("x") }),
				{ kind: "ended", seq: 99, reason: "exit" },
				{ kind: "started", seq: 100, sessionId: "b" },
			],
			first,
		);
		expect(s.restarted).toBe(true);
		expect(s.entries).toEqual([]);
		expect(s.ended).toBeNull();
		expect(s.sessionId).toBe("b");
		expect(s.phase).toBe("live");
		expect(run([attached()], s).restarted).toBe(false);
	});

	it("ended keeps the log", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "agent_message_chunk", ...text("x") }),
			{ kind: "ended", seq: 500, reason: "crashed" },
		]);
		expect(s.entries).toHaveLength(1);
		expect(s.ended).toBe("crashed");
		expect(s.running).toBe(false);
	});

	it("drops items at or below the last seq", () => {
		const s = run([
			attached(),
			{ kind: "update", seq: 5, update: { sessionUpdate: "agent_message_chunk", ...text("a") } },
		]);
		const again = applyItem(
			s,
			{ kind: "update", seq: 5, update: { sessionUpdate: "agent_message_chunk", ...text("a") } },
			0,
		);
		expect(again).toBe(s);
		expect(
			applyItem(s, { kind: "update", seq: 4, update: { sessionUpdate: "plan", entries: [] } }, 0),
		).toBe(s);
	});
});

describe("chunks", () => {
	it("merges consecutive chunks of one message and splits on messageId or interruption", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "user_message_chunk", ...text("hi ") }),
			upd({ sessionUpdate: "user_message_chunk", ...text("there") }),
			upd({ sessionUpdate: "agent_thought_chunk", ...text("hm") }),
			upd({ sessionUpdate: "agent_message_chunk", ...text("a", { messageId: "m1" }) }),
			upd({ sessionUpdate: "agent_message_chunk", ...text("b", { messageId: "m1" }) }),
			upd({ sessionUpdate: "agent_message_chunk", ...text("c", { messageId: "m2" }) }),
			upd(call("t1")),
			upd({ sessionUpdate: "agent_message_chunk", ...text("d", { messageId: "m2" }) }),
		]);
		expect(types(s)).toEqual(["user", "thought", "agent", "agent", "tool", "agent"]);
		expect(s.entries.map((e) => (e.type === "agent" || e.type === "user" ? e.text : ""))).toEqual([
			"hi there",
			"",
			"ab",
			"c",
			"",
			"d",
		]);
		expect(new Set(s.entries.map((e) => e.key)).size).toBe(s.entries.length);
	});

	it("shows non-text blocks as a marker", () => {
		const s = run([
			attached(),
			upd({
				sessionUpdate: "user_message_chunk",
				content: { type: "image", data: "", mimeType: "image/png" },
			}),
		]);
		expect(s.entries[0]).toMatchObject({ type: "user", text: "Image · PNG" });
	});

	it("puts an image's label on its own line when it merges with text", () => {
		const image = (size: number): HarnessUpdate => ({
			sessionUpdate: "user_message_chunk",
			content: { type: "image", data: "", mimeType: "image/png", size },
		});
		const say = (t: string): HarnessUpdate => ({ sessionUpdate: "user_message_chunk", ...text(t) });
		const s = run([
			attached(),
			upd(say("look ")),
			upd(say("here")),
			upd(image(430_080)),
			upd(image(512)),
			upd(say("and")),
			upd(say(" this")),
		]);
		expect(s.entries).toHaveLength(1);
		expect(s.entries[0]).toMatchObject({
			text: "look here\nImage · PNG · 420 KB\nImage · PNG · 512 B\nand this",
		});
	});
});

describe("tool calls and grouping", () => {
	it("merges updates: absent fields stay, content replaces", () => {
		const s = run([
			attached(),
			upd(
				call("t1", {
					rawInput: { a: 1 },
					content: [{ type: "content", content: { type: "text", text: "x" } }],
				}),
			),
			upd({
				sessionUpdate: "tool_call_update",
				toolCallId: "t1",
				status: "completed",
				content: [],
			}),
		]);
		expect(s.toolCalls.t1).toMatchObject({
			status: "completed",
			title: "t1",
			rawInput: { a: 1 },
			content: [],
		});
		expect(s.entries).toHaveLength(1);
	});

	it("an update for an unknown id creates a placeholder", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "tool_call_update", toolCallId: "zz", status: "failed" }),
		]);
		expect(s.toolCalls.zz).toMatchObject({ status: "failed", kind: "other" });
		expect(types(s)).toEqual(["tool"]);
	});

	it("children go under their parent, also when they arrive first", () => {
		const s = run([
			attached(),
			upd(call("c1", { parentToolCallId: "p" })),
			upd({ sessionUpdate: "agent_message_chunk", ...text("sub", { parentToolCallId: "p" }) }),
			upd(call("p", { title: "Agent", kind: "think" })),
			upd(call("g1", { parentToolCallId: "c1" })),
		]);
		expect(s.entries).toHaveLength(1);
		expect(s.toolCalls.p?.title).toBe("Agent");
		expect(childrenOf(s, "p").map((e) => e.type)).toEqual(["tool", "agent"]);
		expect(childrenOf(s, "c1").map((e) => e.type)).toEqual(["tool"]);
		expect(childrenOf(s, "nope")).toEqual([]);
	});
});

describe("turns", () => {
	it("counts tools per turn and times only live turns", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "user_message_chunk", ...text("one") }),
			upd(call("a")),
			upd({ sessionUpdate: "turn_ended", stopReason: "end_turn" }),
			{ kind: "live" },
			upd({ sessionUpdate: "user_message_chunk", ...text("two") }),
			upd(call("b")),
			upd(call("c")),
		]);
		expect(s.turnActive).toBe(true);
		const live = run([upd({ sessionUpdate: "turn_ended", stopReason: "cancelled" })], s);
		const turns = live.entries.filter((e) => e.type === "turn");
		expect(turns[0]).toMatchObject({ stopReason: "end_turn", toolCount: 1 });
		expect(turns[0]).not.toHaveProperty("durationMs");
		expect(turns[1]).toMatchObject({ stopReason: "cancelled", toolCount: 2 });
		expect(turns[1]).toHaveProperty("durationMs");
		expect(live.turnActive).toBe(false);
		expect(live.lastStopReason).toBe("cancelled");
	});

	it("a turn started in the replay has no duration even when it ends live", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "user_message_chunk", ...text("q") }),
			{ kind: "live" },
			upd({ sessionUpdate: "turn_ended", stopReason: "end_turn" }),
		]);
		expect(s.entries.at(-1)).not.toHaveProperty("durationMs");
	});

	it("ended clears turnActive", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "user_message_chunk", ...text("q") }),
			{ kind: "ended", seq: 900, reason: "x" },
		]);
		expect(s.turnActive).toBe(false);
	});
});

describe("other updates", () => {
	it("permission markers resolve by request id", () => {
		const dialog = { requestId: 7, toolCallId: "t", openedAtMs: 1, options: [] };
		const s = run([attached(), upd({ sessionUpdate: "permission_request", dialog })]);
		expect(openPermissions(s)).toHaveLength(1);
		const r = run([upd({ sessionUpdate: "permission_resolved", requestId: 7 })], s);
		expect(r.entries[0]).toMatchObject({ type: "permission", resolved: true });
		expect(openPermissions(r)).toHaveLength(0);
	});

	it("keeps state-only updates and unknown rows", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "usage_update", used: 5, size: 10 }),
			upd({
				sessionUpdate: "available_commands_update",
				availableCommands: [{ name: "x", description: "d" }],
			}),
			upd({ sessionUpdate: "current_mode_update", currentModeId: "plan" }),
			upd({
				sessionUpdate: "plan",
				entries: [{ content: "a", priority: "low", status: "pending" }],
			}),
			upd({
				sessionUpdate: "plan",
				entries: [{ content: "a", priority: "low", status: "completed" }],
			}),
			upd({ sessionUpdate: "unknown", tag: "zzz", raw: { a: 1 } }),
		]);
		expect(s.usage).toEqual({ used: 5, size: 10 });
		expect(s.currentModeId).toBe("plan");
		expect(s.availableCommands).toHaveLength(1);
		expect(types(s)).toEqual(["mode", "plan", "unknown"]);
		expect(s.plan?.[0]?.status).toBe("completed");
	});

	it("renders no row for the adapter's quiet unknown tags", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "unknown", tag: "session_info_update", raw: {} }),
		]);
		expect(s.entries).toHaveLength(0);
	});
});

describe("config options", () => {
	const opts = (mode: string): HarnessUpdate => ({
		sessionUpdate: "config_option_update",
		configOptions: [
			{
				id: "mode",
				name: "Mode",
				currentValue: mode,
				options: [
					{ value: "default", name: "Default" },
					{ value: "plan", name: "Plan" },
				],
			},
			{ id: "model", name: "Model", currentValue: "opus", options: [] },
		],
	});

	it("replaces the list, adds no entry and follows the mode entry", () => {
		const s = run([attached(), upd(opts("default")), upd(opts("plan"))]);
		expect(s.configOptions).toHaveLength(2);
		expect(s.configOptions[0]?.currentValue).toBe("plan");
		expect(s.currentModeId).toBe("plan");
		expect(s.entries).toHaveLength(0);
	});

	it("current_mode_update patches the mode entry and still pushes a row", () => {
		const s = run([
			attached(),
			upd(opts("default")),
			upd({ sessionUpdate: "current_mode_update", currentModeId: "plan" }),
		]);
		expect(s.configOptions[0]?.currentValue).toBe("plan");
		expect(types(s)).toEqual(["mode"]);
	});

	it("current_mode_update leaves an empty list empty", () => {
		const s = run([
			attached(),
			upd({ sessionUpdate: "current_mode_update", currentModeId: "plan" }),
		]);
		expect(s.configOptions).toEqual([]);
	});

	it("ignores a config_option_update at or below the last applied seq", () => {
		const s0 = run([attached(), upd(opts("default"))]);
		const stale: StructuredStreamItem = {
			kind: "update",
			seq: s0.lastSeq ?? 0,
			update: opts("plan"),
		};
		expect(run([stale], s0).configOptions[0]?.currentValue).toBe("default");
	});

	it("attached and started clear the list", () => {
		const s0 = run([attached(), upd(opts("default"))]);
		expect(run([attached()], s0).configOptions).toEqual([]);
		expect(run([{ kind: "started", seq: 500, sessionId: "b" }], s0).configOptions).toEqual([]);
	});
});

describe("session end mid-turn", () => {
	const midTurn = () =>
		run([attached(), upd({ sessionUpdate: "user_message_chunk", ...text("x") })]);
	it("ended during a turn marks the stop reason as session_ended", () => {
		const s = run([{ kind: "ended", seq: 99, reason: "exit" }], midTurn());
		expect(s.turnActive).toBe(false);
		expect(s.lastStopReason).toBe(SESSION_ENDED);
	});
	it("attached during a turn marks it too; otherwise it is null", () => {
		expect(run([attached()], midTurn()).lastStopReason).toBe(SESSION_ENDED);
		expect(run([attached()]).lastStopReason).toBeNull();
	});
	it("ended + started in one batch still reads as a session end, so a queued message is a draft", () => {
		const before = midTurn();
		const s = run(
			[
				{ kind: "ended", seq: 99, reason: "exit" },
				{ kind: "started", seq: 100, sessionId: "b" },
			],
			before,
		);
		expect(s.turnActive).toBe(false);
		expect(s.lastStopReason).toBe(SESSION_ENDED);
		const reason = turnEnd(before.turnActive, s.turnActive, s.lastStopReason);
		expect(reason).toBe(SESSION_ENDED);
		const queued: HeldState = { kind: "queued", text: "hi", images: [] };
		expect(reduceHeld(queued, { type: "turnEnded", stopReason: reason ?? "" })).toEqual({
			kind: "draft",
			text: "hi",
			images: [],
		});
	});
	it("started during a turn marks it too", () => {
		expect(run([{ kind: "started", seq: 100, sessionId: "b" }], midTurn()).lastStopReason).toBe(
			SESSION_ENDED,
		);
	});
});

describe("session death with a queued message (#1163)", () => {
	const midTurn = () =>
		run([attached(), upd({ sessionUpdate: "user_message_chunk", ...text("x") })]);
	const turnError = () => upd({ sessionUpdate: "turn_ended", stopReason: "error" });
	const ended = (): StructuredStreamItem => ({ kind: "ended", seq: ++seq, reason: "exit" });
	const queued: HeldState = { kind: "queued", text: "hi", images: [] };
	const refused: HeldEvent = { type: "sendResult", ok: false, reason: "no session" };
	/** What one render feeds the hold. */
	const commit = (held: HeldState, prev: TranscriptState, next: TranscriptState): HeldState =>
		streamEvents(prev, next).reduce(reduceHeld, held);
	const staysDraft = (h: HeldState) => {
		expect(h).toEqual({ kind: "draft", text: "hi", images: [] });
		const after = reduceHeld(h, { type: "phaseSafe" });
		expect(after).toBe(h);
		expect(shouldSend(h, after)).toBe(false);
	};

	it("ended before the refusal", () => {
		const s0 = midTurn();
		const s1 = run([turnError()], s0);
		let h = commit(queued, s0, s1);
		expect(h).toEqual({ kind: "sending", text: "hi", images: [] });
		h = commit(h, s1, run([ended()], s1));
		staysDraft(reduceHeld(h, refused));
	});
	it("ended after the refusal", () => {
		const s0 = midTurn();
		const s1 = run([turnError()], s0);
		const h = reduceHeld(commit(queued, s0, s1), refused);
		staysDraft(commit(h, s1, run([ended()], s1)));
	});
	it("both in one batch: no send is attempted", () => {
		const s0 = midTurn();
		staysDraft(commit(queued, s0, run([turnError(), ended()], s0)));
	});
	it("ended + started in one batch still raises the count", () => {
		const s0 = midTurn();
		const items = [turnError(), ended()];
		const s = run([...items, { kind: "started", seq: ++seq, sessionId: "b" }], s0);
		expect(s.sessionEnds).toBe(s0.sessionEnds + 1);
		staysDraft(commit(queued, s0, s));
	});
	it("attached and started keep the count, a stale ended does not raise it", () => {
		const s0 = midTurn();
		const s = run([turnError(), ended()], s0);
		expect(s.sessionEnds).toBe(1);
		expect(run([attached()], s).sessionEnds).toBe(1);
		expect(run([{ kind: "started", seq: ++seq, sessionId: "b" }], s).sessionEnds).toBe(1);
		expect(run([{ kind: "ended", seq: 0, reason: "exit" }], s).sessionEnds).toBe(1);
	});
});

describe("returnNotice (#1163)", () => {
	const queued: HeldState = { kind: "queued", text: "hi", images: [] };
	const sending: HeldState = { kind: "sending", text: "hi", images: [] };
	const notice = (prev: HeldState, event: HeldEvent) =>
		returnNotice(prev, reduceHeld(prev, event), event);
	const ENDED = "session ended · message kept as a draft";

	it("names a session end, also when the refusal arrives after it", () => {
		expect(notice(queued, { type: "sessionEnded" })).toBe(ENDED);
		expect(notice(queued, { type: "turnEnded", stopReason: SESSION_ENDED })).toBe(ENDED);
		const over = reduceHeld(sending, { type: "sessionEnded" });
		expect(notice(over, { type: "sendResult", ok: false, reason: "no session" })).toBe(ENDED);
	});
	it("names a cancelled turn", () => {
		expect(notice(queued, { type: "turnEnded", stopReason: "cancelled" })).toBe(
			"Turn cancelled · queued message kept as a draft",
		);
	});
	it("says nothing for unqueue or an accepted send", () => {
		expect(notice(queued, { type: "unqueue" })).toBeNull();
		expect(notice(sending, { type: "sendResult", ok: true })).toBeNull();
	});
});

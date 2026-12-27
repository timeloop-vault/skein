// The reducer's handling of Skein's own stream updates: the replayed history
// brackets (#946) and a failed session start (#964).

import { describe, expect, it } from "vitest";
import { turnsBefore } from "./layout.ts";
import { turnEnd } from "./promptLogic.ts";
import {
	applyItem,
	childrenOf,
	initialTranscript,
	restartedText,
	type TranscriptState,
} from "./transcript.ts";
import type { HarnessUpdate, JsonValue, StructuredStreamItem } from "./types.ts";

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
const marker = (tag: string, raw: JsonValue = {}): StructuredStreamItem =>
	upd({ sessionUpdate: "unknown", tag, raw });
const user = (t: string, messageId: string) =>
	upd({ sessionUpdate: "user_message_chunk", ...text(t, { messageId }) });
const agent = (t: string, messageId?: string, extra: object = {}) =>
	upd({
		sessionUpdate: "agent_message_chunk",
		...text(t, { ...(messageId ? { messageId } : {}), ...extra }),
	});
const call = (id: string) =>
	upd({
		sessionUpdate: "tool_call",
		toolCallId: id,
		title: id,
		kind: "read",
		status: "completed",
		content: [],
		locations: [],
	});
const ended = (): StructuredStreamItem => ({ kind: "ended", seq: ++seq, reason: "exit" });
const started = (): StructuredStreamItem => ({ kind: "started", seq: ++seq, sessionId: "b" });
const turnEnded = () => upd({ sessionUpdate: "turn_ended", stopReason: "end_turn" });
const attached: StructuredStreamItem = {
	kind: "attached",
	sessionId: "s1",
	running: true,
	truncated: false,
};
const noSession: StructuredStreamItem = {
	kind: "attached",
	sessionId: null,
	running: false,
	truncated: false,
};
const live: StructuredStreamItem = { kind: "live" };

/** A resumed session's replayed history: two user messages, a tool call, replies. */
const history = (truncated = false): StructuredStreamItem[] => [
	marker("skein_history_begin", { truncated }),
	user("first", "u1"),
	call("h1"),
	agent("one", "a1"),
	user("second", "u2"),
	agent("two", "a2"),
	marker("skein_history_end"),
];

const run = (items: StructuredStreamItem[], start = initialTranscript()): TranscriptState =>
	items.reduce((s, item, i) => applyItem(s, item, 1000 + i), start);
const types = (s: TranscriptState) => s.entries.map((e) => e.type);
/** Entries without their keys, to compare two ways of arriving at them. */
const shape = (s: TranscriptState) => s.entries.map(({ key: _, ...e }) => e);

describe("replayed history", () => {
	it("gives the same entries before and after `live`", () => {
		const items = history();
		const late = run([attached, ...items, live]);
		const early = run([attached, live, ...items]);
		const split = run([attached, ...items.slice(0, 4), live, ...items.slice(4)]);
		expect(types(late)).toEqual([
			"user",
			"tool",
			"agent",
			"historyTurn",
			"user",
			"agent",
			"historyDivider",
		]);
		expect(shape(early)).toEqual(shape(late));
		expect(shape(split)).toEqual(shape(late));
		expect(early.entries.every((e) => e.atMs === undefined)).toBe(true);
	});

	it("never starts or ends a turn, so nothing held is sent", () => {
		let s = run([attached, live]);
		for (const item of history()) {
			const next = applyItem(s, item, 1);
			expect(next.turnActive).toBe(false);
			expect(turnEnd(s.turnActive, next.turnActive, next.lastStopReason)).toBeNull();
			s = next;
		}
		expect(s.history).toBeNull();
		expect(s.lastStopReason).toBeNull();
	});

	it("a live turn after it starts normally and counts its tools from zero", () => {
		const open = run([attached, live, ...history(), user("now", "u3"), call("n1")]);
		expect(open.turnActive).toBe(true);
		const s = run([turnEnded()], open);
		expect(s.entries.at(-1)).toMatchObject({ type: "turn", toolCount: 1 });
		expect(s.entries.at(-1)).toHaveProperty("durationMs");
		expect(s.entries.at(-3)).toHaveProperty("atMs");
	});

	it("a turn with no user message after it carries no history tools", () => {
		const s = run([attached, ...history(), turnEnded()]);
		expect(s.entries.at(-1)).toMatchObject({ type: "turn", toolCount: 0 });
	});

	it("puts the truncated flag on the divider, false when raw is malformed", () => {
		const last = (items: StructuredStreamItem[]) => run([attached, ...items]).entries.at(-1);
		expect(last(history(true))).toMatchObject({ type: "historyDivider", truncated: true });
		expect(last(history())).toMatchObject({ type: "historyDivider", truncated: false });
		const bad = [marker("skein_history_begin", null), marker("skein_history_end", null)];
		expect(last(bad)).toMatchObject({ type: "historyDivider", truncated: false });
		expect(types(run([attached, ...bad]))).toEqual(["historyDivider"]);
	});

	it("keeps history messages apart, and apart from live chunks", () => {
		const s = run([
			attached,
			marker("skein_history_begin"),
			agent("a", "m1"),
			agent("b", "m2"),
			agent("c"),
			agent("d"),
			marker("skein_history_end"),
			agent("e"),
		]);
		expect(s.entries.map((e) => (e.type === "agent" ? e.text : e.type))).toEqual([
			"a",
			"b",
			"c",
			"d",
			"historyDivider",
			"e",
		]);
	});

	it("shows Claude Code's cancel marker as a cancelled turn and hides its filler reply", () => {
		const s = run([
			attached,
			marker("skein_history_begin"),
			user("one", "u1"),
			user("[Request interrupted by user for tool use]", "u2"),
			agent("No response requested.", "3829e016"),
			user("two", "u3"),
			agent("No response requested.", "msg_1"),
			marker("skein_history_end"),
		]);
		expect(types(s)).toEqual(["user", "interrupted", "user", "agent", "historyDivider"]);
		expect(turnsBefore(s.entries)).toEqual([0, 1, 2, 2, 2]);
	});

	it("shows the same texts when they arrive live", () => {
		const s = run([
			attached,
			live,
			user("[Request interrupted by user]", "u1"),
			agent("No response requested.", "3829e016"),
		]);
		expect(types(s)).toEqual(["user", "agent"]);
	});

	it("does not join a live chunk to a history child entry", () => {
		const sub = () => agent("x", "m", { parentToolCallId: "p" });
		const begin = marker("skein_history_begin");
		const s = run([attached, begin, sub(), marker("skein_history_end"), sub()]);
		expect(childrenOf(s, "p")).toHaveLength(2);
	});

	it("attached, started and ended leave history mode", () => {
		const s = run([attached, marker("skein_history_begin")]);
		expect(s.history).not.toBeNull();
		expect(run([attached], s).history).toBeNull();
		expect(run([started()], s).history).toBeNull();
		expect(run([ended()], s).history).toBeNull();
	});
});

describe("late attach to a resumed session (#1139)", () => {
	const dividers = (s: TranscriptState) => types(s).filter((t) => /Divider$/.test(t));

	it("shows only the history divider when a message follows the history", () => {
		const s = run([attached, started(), ...history(), agent("Remote Control connected"), live]);
		expect(types(s).slice(-2)).toEqual(["historyDivider", "agent"]);
		expect(dividers(s)).toEqual(["historyDivider"]);
	});

	it("shows only the history divider when nothing follows the history", () => {
		const s = run([attached, started(), ...history(), live]);
		expect(types(s).at(-1)).toBe("historyDivider");
		expect(dividers(s)).toEqual(["historyDivider"]);
	});

	it("shows only the history divider when whole turns follow the history", () => {
		const s = run([attached, ...history(), user("now", "u3"), turnEnded(), live]);
		expect(dividers(s)).toEqual(["historyDivider"]);
	});

	it("keeps the replay divider when the log lost the history", () => {
		const s = run([{ ...attached, truncated: true }, started(), agent("x", "m"), live]);
		expect(dividers(s)).toEqual(["replayDivider"]);
	});
});

describe("replay divider count", () => {
	it("counts the history's turns when the session ended before the history did", () => {
		const s = run([attached, ...history().slice(0, -1), ended(), live]);
		const at = s.entries.findIndex((e) => e.type === "replayDivider");
		expect(turnsBefore(s.entries)[at]).toBe(2);
	});
});

describe("restart divider", () => {
	const restarted = () => run([attached, live, started()]);

	it("says the conversation was resumed when history follows", () => {
		// Built first: items carry increasing seqs.
		const before = restarted();
		const s = run(history(), before);
		expect(s.restarted).toBe(true);
		expect(restartedText(s)).toBe("harness restarted · conversation resumed");
		const open = restarted();
		const arriving = run([marker("skein_history_begin")], open);
		expect(restartedText(arriving)).toBe("harness restarted · conversation resumed");
	});

	it("says new session when no history follows", () => {
		const before = restarted();
		const s = run([agent("x", "m")], before);
		expect(restartedText(s)).toBe("harness restarted · new session");
	});
});

describe("truncated replay", () => {
	const cut: StructuredStreamItem = { ...attached, truncated: true };

	it("keeps the notice before the session's items through the replayed `started`", () => {
		const s = run([cut, started(), agent("x", "m"), live]);
		expect(s.truncated).toBe(true);
		expect(types(s)).toEqual(["truncated", "agent", "replayDivider"]);
	});

	it("adds none when nothing was lost", () => {
		const s = run([attached, started(), agent("x", "m"), live]);
		expect(s.truncated).toBe(false);
		expect(types(s)).toEqual(["agent", "replayDivider"]);
	});

	it("is cleared by a live `started`", () => {
		const s = run([cut, started(), agent("x", "m"), live, ended(), started()]);
		expect(s.truncated).toBe(false);
		expect(s.entries).toEqual([]);
	});
});

describe("dropped option", () => {
	const notice = { configId: "model", value: "old", current: "opus" };
	const dropped = () => marker("skein_option_dropped", notice);
	const snapshot = () => upd({ sessionUpdate: "config_option_update", configOptions: [] });

	it("adds a row where it arrived and starts no turn", () => {
		const s = run([attached, started(), dropped(), agent("x", "m")]);
		expect(types(s)).toEqual(["optionDropped", "agent"]);
		expect(s.entries[0]).toMatchObject({ notice });
		expect(s.turnActive).toBe(false);
	});

	it("is not counted as replayed content", () => {
		// The daemon's order: started, options snapshot, history, notices, live.
		const s = run([
			attached,
			started(),
			snapshot(),
			marker("skein_history_begin"),
			user("hi", "u"),
			marker("skein_history_end"),
			dropped(),
			live,
		]);
		expect(types(s)).toEqual(["user", "historyDivider", "optionDropped"]);
	});

	it("adds no divider to a new session that only has a notice", () => {
		const s = run([attached, started(), snapshot(), dropped(), live]);
		expect(types(s)).toEqual(["optionDropped"]);
	});

	it("falls back to the unknown row when malformed", () => {
		const s = run([attached, marker("skein_option_dropped", { configId: "model" })]);
		expect(types(s)).toEqual(["unknown"]);
	});

	it("is reset by `started`", () => {
		expect(run([attached, dropped(), started()]).entries).toEqual([]);
	});
});

describe("failed start", () => {
	const failed = (raw: JsonValue = { message: "no adapter" }) => marker("skein_start_failed", raw);

	it("is kept with no session, and adds no row", () => {
		const s = run([noSession, live, failed()]);
		expect(s.startFailure).toBe("no adapter");
		expect(s.sessionId).toBeNull();
		expect(s.entries).toEqual([]);
	});

	it("is kept after `ended`, with the earlier items, until `started`", () => {
		const s = run([attached, agent("x", "m"), ended(), failed()]);
		expect(types(s)).toEqual(["agent"]);
		expect(s.startFailure).toBe("no adapter");
		expect(run([started()], s).startFailure).toBeNull();
	});

	it("is re-applied by the replay after `attached`", () => {
		const item = failed();
		const s = run([noSession, item]);
		expect(run([noSession], s).startFailure).toBeNull();
		expect(run([noSession, item, live], s).startFailure).toBe("no adapter");
	});

	it("keeps a trust code until `attached` or `started`, null when uncoded", () => {
		const coded = failed({ message: "untrusted", code: "folder_untrusted" });
		const s = run([noSession, coded]);
		expect(s.startFailureCode).toBe("folder_untrusted");
		expect(run([noSession], s).startFailureCode).toBeNull();
		expect(run([started()], s).startFailureCode).toBeNull();
		expect(run([failed()], s).startFailureCode).toBeNull();
	});

	it("reads a malformed raw as an unknown reason", () => {
		for (const raw of [null, {}, "x", { message: 1 }]) {
			expect(run([noSession, failed(raw)]).startFailure).toBe("unknown reason");
		}
	});
});

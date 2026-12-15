// The structured view's transcript: a pure fold of the daemon's stream items
// (#938) into the ordered entries the view renders. No React, no Tauri.
//
// Contract choices (see docs/structured-mode.md, "Session updates stream"):
// - `attached` and `started` reset the content. A `started` that arrives LIVE
//   after an earlier session in this view also sets `restarted`, so the UI can
//   draw a "harness restarted" divider at the top of the fresh transcript
//   instead of the old one vanishing without a word. `restarted` stays set
//   until the next `attached`.
// - Items carry no timestamps. Live items (after `live`) get `atMs` from the
//   caller's clock; replayed ones have none, so a turn's `durationMs` needs
//   its start and end both live.
// - Chunks merge into the previous entry only when same kind, container and
//   `messageId`. Chunks and tool calls with `parentToolCallId` live in that
//   parent's child list (`childrenOf`), never at the top level.

import { applyCurrentMode, modeValue } from "./sessionOptions.ts";
import type {
	AvailableCommand,
	ConfigOption,
	ContentBlock,
	Cost,
	HarnessUpdate,
	JsonValue,
	PendingDialog,
	PlanEntry,
	StructuredStreamItem,
	ToolCall,
	ToolCallUpdate,
} from "./types.ts";

interface EntryBase {
	/** Stable across the transcript's life, unique within it. */
	key: string;
	/** Wall-clock ms, only for items that arrived live. */
	atMs?: number;
}

export type TextEntryType = "user" | "agent" | "thought";

export type TranscriptEntry =
	| (EntryBase & { type: TextEntryType; text: string; messageId?: string })
	| (EntryBase & { type: "tool"; toolCallId: string })
	| (EntryBase & { type: "plan"; entries: PlanEntry[] })
	| (EntryBase & { type: "mode"; modeId: string })
	| (EntryBase & {
			type: "permission";
			requestId: string | number;
			dialog: PendingDialog;
			resolved: boolean;
	  })
	| (EntryBase & {
			type: "turn";
			stopReason: string;
			toolCount: number;
			durationMs?: number;
	  })
	| (EntryBase & { type: "unknown"; tag: string; raw: JsonValue })
	| (EntryBase & { type: "replayDivider" })
	| (EntryBase & { type: "truncated" });

/** Unmodelled ACP tags the claude adapter sends every session that carry
 *  nothing for the transcript; any other unknown tag still renders a row. */
export const QUIET_UNKNOWN_TAGS: ReadonlySet<string> = new Set(["session_info_update"]);

export interface Usage {
	used: number;
	size: number;
	cost?: Cost;
}

/** `lastStopReason` when the session ended or was replaced while a turn ran:
 *  no `turn_ended` will come, and a queued message must not be sent. */
export const SESSION_ENDED = "session_ended";

export interface TranscriptState {
	sessionId: string | null;
	running: boolean;
	truncated: boolean;
	/** `replaying` until the stream's `live` item. */
	phase: "replaying" | "live";
	/** Reason of the last `ended`; null while the session runs. */
	ended: string | null;
	/** A new session started live over an earlier one in this view. */
	restarted: boolean;
	entries: TranscriptEntry[];
	/** Child entries by parent tool call id. */
	children: Record<string, TranscriptEntry[]>;
	toolCalls: Record<string, ToolCall>;
	turnActive: boolean;
	lastStopReason: string | null;
	availableCommands: AvailableCommand[];
	currentModeId: string | null;
	configOptions: ConfigOption[];
	usage: Usage | null;
	plan: PlanEntry[] | null;
	/** Highest `seq` applied since the last reset. */
	lastSeq: number | null;
	nextKey: number;
	turnToolCount: number;
	turnStartMs: number | undefined;
}

export function initialTranscript(): TranscriptState {
	return {
		sessionId: null,
		running: false,
		truncated: false,
		phase: "replaying",
		ended: null,
		restarted: false,
		entries: [],
		children: {},
		toolCalls: {},
		turnActive: false,
		lastStopReason: null,
		availableCommands: [],
		currentModeId: null,
		configOptions: [],
		usage: null,
		plan: null,
		lastSeq: null,
		nextKey: 0,
		turnToolCount: 0,
		turnStartMs: undefined,
	};
}

export function childrenOf(state: TranscriptState, toolCallId: string): TranscriptEntry[] {
	return state.children[toolCallId] ?? [];
}

/** Dialogs opened and not yet resolved, in order. */
export function openPermissions(state: TranscriptState): TranscriptEntry[] {
	return state.entries.filter((e) => e.type === "permission" && !e.resolved);
}

/** The text of one content block, as the transcript shows it inline. */
export function blockText(block: ContentBlock): string {
	switch (block.type) {
		case "text":
			return block.text;
		case "resource_link":
			return block.title ?? block.name;
		default:
			return `[${block.type}]`;
	}
}

const isLive = (s: TranscriptState): boolean => s.phase === "live";

function stamp(s: TranscriptState, nowMs: number): { atMs?: number } {
	return isLive(s) ? { atMs: nowMs } : {};
}

/** Append `make(key)` to the top level or to a parent's child list. */
function push(
	s: TranscriptState,
	parent: string | undefined,
	make: (key: string) => TranscriptEntry,
): void {
	const entry = make(`e${s.nextKey++}`);
	if (parent === undefined) {
		s.entries = [...s.entries, entry];
	} else {
		s.children = { ...s.children, [parent]: [...(s.children[parent] ?? []), entry] };
	}
}

function replaceLast(s: TranscriptState, parent: string | undefined, entry: TranscriptEntry): void {
	if (parent === undefined) {
		s.entries = [...s.entries.slice(0, -1), entry];
	} else {
		s.children = { ...s.children, [parent]: [...(s.children[parent] ?? []).slice(0, -1), entry] };
	}
}

function lastOf(s: TranscriptState, parent: string | undefined): TranscriptEntry | undefined {
	const list = parent === undefined ? s.entries : s.children[parent];
	return list?.[list.length - 1];
}

function emptyCall(toolCallId: string): ToolCall {
	return { toolCallId, title: "", kind: "other", status: "pending", content: [], locations: [] };
}

/** Merge a call or an update into a call: an absent field is unchanged. */
function mergeCall(base: ToolCall, patch: ToolCall | ToolCallUpdate): ToolCall {
	const out: Record<string, unknown> = { ...base };
	for (const [k, v] of Object.entries(patch)) {
		if (k !== "sessionUpdate" && v !== undefined) out[k] = v;
	}
	return out as unknown as ToolCall;
}

/** Make sure a tool call exists; a new one is placed in its parent (or at the top). */
function ensureCall(
	s: TranscriptState,
	toolCallId: string,
	nowMs: number,
	patch?: ToolCall | ToolCallUpdate,
): void {
	const existing = s.toolCalls[toolCallId];
	const merged = mergeCall(existing ?? emptyCall(toolCallId), patch ?? { toolCallId });
	s.toolCalls = { ...s.toolCalls, [toolCallId]: merged };
	if (existing) return;
	s.turnToolCount++;
	const parent = merged.parentToolCallId;
	if (parent !== undefined) ensureCall(s, parent, nowMs);
	const at = stamp(s, nowMs);
	push(s, parent, (key) => ({ key, ...at, type: "tool", toolCallId }));
}

function addChunk(
	s: TranscriptState,
	type: TextEntryType,
	chunk: { content: ContentBlock; messageId?: string; parentToolCallId?: string },
	nowMs: number,
): void {
	const parent = chunk.parentToolCallId;
	if (parent !== undefined) ensureCall(s, parent, nowMs);
	const text = blockText(chunk.content);
	const last = lastOf(s, parent);
	if (last && last.type === type && last.messageId === chunk.messageId) {
		replaceLast(s, parent, { ...last, text: last.text + text });
		return;
	}
	const at = stamp(s, nowMs);
	push(s, parent, (key) => ({
		key,
		...at,
		type,
		text,
		...(chunk.messageId !== undefined ? { messageId: chunk.messageId } : {}),
	}));
}

function applyUpdate(s: TranscriptState, update: HarnessUpdate, nowMs: number): void {
	switch (update.sessionUpdate) {
		case "user_message_chunk":
			if (update.parentToolCallId === undefined && !s.turnActive) {
				s.turnActive = true;
				s.turnToolCount = 0;
				s.turnStartMs = isLive(s) ? nowMs : undefined;
			}
			addChunk(s, "user", update, nowMs);
			return;
		case "agent_message_chunk":
			addChunk(s, "agent", update, nowMs);
			return;
		case "agent_thought_chunk":
			addChunk(s, "thought", update, nowMs);
			return;
		case "tool_call":
		case "tool_call_update":
			ensureCall(s, update.toolCallId, nowMs, update);
			return;
		case "plan": {
			s.plan = update.entries;
			const last = lastOf(s, undefined);
			if (last?.type === "plan") {
				replaceLast(s, undefined, { ...last, entries: update.entries });
				return;
			}
			const at = stamp(s, nowMs);
			push(s, undefined, (key) => ({ key, ...at, type: "plan", entries: update.entries }));
			return;
		}
		case "available_commands_update":
			s.availableCommands = update.availableCommands;
			return;
		case "current_mode_update": {
			s.currentModeId = update.currentModeId;
			s.configOptions = applyCurrentMode(s.configOptions, update.currentModeId);
			const at = stamp(s, nowMs);
			push(s, undefined, (key) => ({ key, ...at, type: "mode", modeId: update.currentModeId }));
			return;
		}
		case "config_option_update":
			s.configOptions = update.configOptions;
			s.currentModeId = modeValue(s.configOptions) ?? s.currentModeId;
			return;
		case "usage_update":
			s.usage = {
				used: update.used,
				size: update.size,
				...(update.cost ? { cost: update.cost } : {}),
			};
			return;
		case "turn_ended": {
			const at = stamp(s, nowMs);
			const toolCount = s.turnToolCount;
			const durationMs =
				s.turnStartMs !== undefined && isLive(s) ? Math.max(0, nowMs - s.turnStartMs) : undefined;
			push(s, undefined, (key) => ({
				key,
				...at,
				type: "turn",
				stopReason: update.stopReason,
				toolCount,
				...(durationMs !== undefined ? { durationMs } : {}),
			}));
			s.turnActive = false;
			s.lastStopReason = update.stopReason;
			s.turnToolCount = 0;
			s.turnStartMs = undefined;
			return;
		}
		case "permission_request": {
			const at = stamp(s, nowMs);
			push(s, undefined, (key) => ({
				key,
				...at,
				type: "permission",
				requestId: update.dialog.requestId,
				dialog: update.dialog,
				resolved: false,
			}));
			return;
		}
		case "permission_resolved":
			s.entries = s.entries.map((e) =>
				e.type === "permission" && e.requestId === update.requestId && !e.resolved
					? { ...e, resolved: true }
					: e,
			);
			return;
		case "unknown": {
			if (QUIET_UNKNOWN_TAGS.has(update.tag)) return;
			const at = stamp(s, nowMs);
			push(s, undefined, (key) => ({
				key,
				...at,
				type: "unknown",
				tag: update.tag,
				raw: update.raw,
			}));
			return;
		}
	}
}

/** Fold one stream item into the transcript; returns a new state. `nowMs`
 *  stamps live items only. */
export function applyItem(
	state: TranscriptState,
	item: StructuredStreamItem,
	nowMs: number,
): TranscriptState {
	switch (item.kind) {
		case "attached": {
			const s: TranscriptState = {
				...initialTranscript(),
				sessionId: item.sessionId,
				running: item.running,
				truncated: item.truncated,
				lastStopReason: state.turnActive ? SESSION_ENDED : null,
			};
			if (item.truncated) push(s, undefined, (key) => ({ key, type: "truncated" }));
			return s;
		}
		case "started":
			return {
				...initialTranscript(),
				sessionId: item.sessionId,
				running: true,
				truncated: false,
				phase: state.phase,
				restarted: state.restarted || (state.phase === "live" && state.sessionId !== null),
				// `ended` + `started` can land in one render: keep the mark `ended` left.
				lastStopReason: state.turnActive ? SESSION_ENDED : state.lastStopReason,
				lastSeq: item.seq,
			};
		case "live": {
			if (state.phase === "live") return state;
			const s = { ...state, phase: "live" as const };
			if (state.entries.some((e) => e.type !== "truncated")) {
				push(s, undefined, (key) => ({ key, type: "replayDivider" }));
			}
			return s;
		}
		case "ended":
			if (state.lastSeq !== null && item.seq <= state.lastSeq) return state;
			return {
				...state,
				ended: item.reason,
				running: false,
				turnActive: false,
				lastStopReason: state.turnActive ? SESSION_ENDED : state.lastStopReason,
				lastSeq: item.seq,
			};
		case "update": {
			if (state.lastSeq !== null && item.seq <= state.lastSeq) return state;
			const s = { ...state, lastSeq: item.seq };
			applyUpdate(s, item.update, nowMs);
			return s;
		}
	}
}

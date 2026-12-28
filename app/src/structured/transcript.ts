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
// - Between `skein_history_begin` and `_end` (#946) the items are a resumed
//   session's earlier conversation: they start no turn and get no time.

import { applyCurrentMode, modeValue } from "./sessionOptions.ts";
import {
	HISTORY_BEGIN_TAG,
	HISTORY_END_TAG,
	historyTruncated,
	OPTION_DROPPED_TAG,
	type OptionDropped,
	optionDropped,
	START_FAILED_TAG,
	type StartFailedCode,
	startFailedCode,
	startFailedMessage,
} from "./skeinTags.ts";
import {
	addChunk,
	ensureCall,
	hasMessages,
	isLive,
	lastOf,
	push,
	replaceLast,
	stamp,
} from "./transcriptEntries.ts";
import type {
	AvailableCommand,
	ConfigOption,
	Cost,
	HarnessUpdate,
	JsonValue,
	PendingDialog,
	PlanEntry,
	StructuredStreamItem,
	ToolCall,
} from "./types.ts";

interface EntryBase {
	/** Stable across the transcript's life, unique within it. */
	key: string;
	/** Wall-clock ms, only for items that arrived live. */
	atMs?: number;
}

export type TextEntryType = "user" | "agent" | "thought";

export type TranscriptEntry =
	| (EntryBase & { type: TextEntryType; text: string; messageId?: string; history?: boolean })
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
	/** A saved session option the daemon dropped at start (#963). */
	| (EntryBase & { type: "optionDropped"; notice: OptionDropped })
	| (EntryBase & { type: "replayDivider" })
	/** Boundary between two turns of the replayed history. */
	| (EntryBase & { type: "historyTurn" })
	/** The user cancelled this turn of the replayed history. */
	| (EntryBase & { type: "interrupted" })
	/** End of the replayed history; `truncated` when older messages were left out. */
	| (EntryBase & { type: "historyDivider"; truncated: boolean })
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
	/** `ended` items seen; `attached` and `started` keep the count. */
	sessionEnds: number;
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
	/** Set while the replayed history is arriving. */
	history: { truncated: boolean } | null;
	/** Why the latest session start failed; cleared by `started`. */
	startFailure: string | null;
	/** Set when that failure is a folder-trust refusal. */
	startFailureCode: StartFailedCode | null;
}

export function initialTranscript(): TranscriptState {
	return {
		sessionId: null,
		running: false,
		truncated: false,
		phase: "replaying",
		ended: null,
		sessionEnds: 0,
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
		history: null,
		startFailure: null,
		startFailureCode: null,
	};
}

export function childrenOf(state: TranscriptState, toolCallId: string): TranscriptEntry[] {
	return state.children[toolCallId] ?? [];
}

/** Dialogs opened and not yet resolved, in order. */
export function openPermissions(state: TranscriptState): TranscriptEntry[] {
	return state.entries.filter((e) => e.type === "permission" && !e.resolved);
}

/** The log holds a resumed session's whole history, closed by its divider. */
const hasHistory = (s: TranscriptState): boolean =>
	s.entries.some((e) => e.type === "historyDivider");

/** The divider text after a live restart: history in the new log means the
 *  conversation was resumed, none that it is a new session. */
export function restartedText(state: TranscriptState): string {
	const resumed = state.history !== null || hasHistory(state);
	return `harness restarted · ${resumed ? "conversation resumed" : "new session"}`;
}

/** Skein's own markers; true when the tag was one. */
function applyMarker(s: TranscriptState, tag: string, raw: JsonValue): boolean {
	switch (tag) {
		case HISTORY_BEGIN_TAG:
			s.history = { truncated: historyTruncated(raw) };
			return true;
		case HISTORY_END_TAG: {
			const truncated = s.history?.truncated ?? false;
			s.history = null;
			s.turnActive = false;
			s.turnToolCount = 0;
			s.turnStartMs = undefined;
			push(s, undefined, (key) => ({ key, type: "historyDivider", truncated }));
			return true;
		}
		case START_FAILED_TAG:
			s.startFailure = startFailedMessage(raw);
			s.startFailureCode = startFailedCode(raw);
			return true;
		default:
			return false;
	}
}

function applyUpdate(s: TranscriptState, update: HarnessUpdate, nowMs: number): void {
	switch (update.sessionUpdate) {
		case "user_message_chunk":
			if (update.parentToolCallId === undefined && !s.turnActive && s.history === null) {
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
			if (applyMarker(s, update.tag, update.raw) || QUIET_UNKNOWN_TAGS.has(update.tag)) return;
			const at = stamp(s, nowMs);
			const notice = update.tag === OPTION_DROPPED_TAG ? optionDropped(update.raw) : null;
			if (notice) {
				push(s, undefined, (key) => ({ key, ...at, type: "optionDropped", notice }));
				return;
			}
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
				sessionEnds: state.sessionEnds,
				lastStopReason: state.turnActive ? SESSION_ENDED : null,
			};
			if (item.truncated) push(s, undefined, (key) => ({ key, type: "truncated" }));
			return s;
		}
		case "started": {
			// A replayed `started` is the log `attached` described, so what it lost
			// stays lost; a live one begins a new, whole log.
			const truncated = state.phase === "replaying" && state.truncated;
			const s: TranscriptState = {
				...initialTranscript(),
				sessionId: item.sessionId,
				running: true,
				truncated,
				phase: state.phase,
				sessionEnds: state.sessionEnds,
				restarted: state.restarted || (state.phase === "live" && state.sessionId !== null),
				// `ended` + `started` can land in one render: keep the mark `ended` left.
				lastStopReason: state.turnActive ? SESSION_ENDED : state.lastStopReason,
				lastSeq: item.seq,
			};
			if (truncated) push(s, undefined, (key) => ({ key, type: "truncated" }));
			return s;
		}
		case "live": {
			if (state.phase === "live") return state;
			const s = { ...state, phase: "live" as const };
			// A resumed session's history ends in its own divider, and mid-history that
			// one is still to come. What follows it is this session, not a replay (#1139).
			const resumed = state.history !== null || hasHistory(state);
			if (!resumed && hasMessages(state.entries)) {
				push(s, undefined, (key) => ({ key, type: "replayDivider" }));
			}
			return s;
		}
		case "ended":
			if (state.lastSeq !== null && item.seq <= state.lastSeq) return state;
			return {
				...state,
				ended: item.reason,
				sessionEnds: state.sessionEnds + 1,
				running: false,
				turnActive: false,
				history: null,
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

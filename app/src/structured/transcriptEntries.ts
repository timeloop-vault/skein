// The transcript reducer's entry-list operations: appending to the top level or
// a sub-agent's child list, merging message chunks and tool calls. They mutate
// the state copy `applyItem` made, replacing each list they change.

import { isFillerReply, isInterruptMarker } from "./claudeRows.ts";
import { imageLabel } from "./promptImages.ts";
import type { TextEntryType, TranscriptEntry, TranscriptState } from "./transcript.ts";
import type { ContentBlock, ToolCall, ToolCallUpdate } from "./types.ts";

/** The text of one content block, as the transcript shows it inline. */
function blockText(block: ContentBlock): string {
	switch (block.type) {
		case "text":
			return block.text;
		case "resource_link":
			return block.title ?? block.name;
		case "image":
			return imageLabel(block.mimeType, block.size);
		default:
			return `[${block.type}]`;
	}
}

export const isLive = (s: TranscriptState): boolean => s.phase === "live";

/** Only live items get a time; replayed history never does (#946). */
export function stamp(s: TranscriptState, nowMs: number): { atMs?: number } {
	return isLive(s) && s.history === null ? { atMs: nowMs } : {};
}

/** Whether anything of a conversation is in the list: Skein's own notices about
 *  the log or the session start don't count. */
export const hasMessages = (entries: TranscriptEntry[]): boolean =>
	entries.some((e) => e.type !== "truncated" && e.type !== "optionDropped");

/** Append `make(key)` to the top level or to a parent's child list. */
export function push(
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

export function replaceLast(
	s: TranscriptState,
	parent: string | undefined,
	entry: TranscriptEntry,
): void {
	if (parent === undefined) {
		s.entries = [...s.entries.slice(0, -1), entry];
	} else {
		s.children = { ...s.children, [parent]: [...(s.children[parent] ?? []).slice(0, -1), entry] };
	}
}

export function lastOf(
	s: TranscriptState,
	parent: string | undefined,
): TranscriptEntry | undefined {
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
export function ensureCall(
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

export function addChunk(
	s: TranscriptState,
	type: TextEntryType,
	chunk: { content: ContentBlock; messageId?: string; parentToolCallId?: string },
	nowMs: number,
): void {
	const parent = chunk.parentToolCallId;
	if (parent !== undefined) ensureCall(s, parent, nowMs);
	const text = blockText(chunk.content);
	const isImage = chunk.content.type === "image";
	const inHistory = s.history !== null;
	const last = lastOf(s, parent);
	// History and live never join, and history messages join only by id.
	if (
		last &&
		last.type === type &&
		last.messageId === chunk.messageId &&
		(last.history === true) === inHistory &&
		(!inHistory || chunk.messageId !== undefined)
	) {
		// An image's label has a line of its own.
		const apart = (isImage || last.endsWithImage) && last.text !== "" && !text.startsWith("\n");
		const joined = `${last.text}${apart && !last.text.endsWith("\n") ? "\n" : ""}${text}`;
		replaceLast(s, parent, { ...last, text: joined, endsWithImage: isImage });
		return;
	}
	// Claude Code's own rows are in the transcript it resumes from, never live.
	if (inHistory && type === "agent" && isFillerReply(text, chunk.messageId)) return;
	if (inHistory && type === "user" && isInterruptMarker(text)) {
		push(s, parent, (key) => ({ key, type: "interrupted" }));
		return;
	}
	// Each earlier message of the user's opens a history turn; no turn state changes.
	// After a cancelled turn its own line is the boundary.
	if (
		inHistory &&
		type === "user" &&
		parent === undefined &&
		hasMessages(s.entries) &&
		last?.type !== "interrupted"
	) {
		push(s, undefined, (key) => ({ key, type: "historyTurn" }));
	}
	const at = stamp(s, nowMs);
	push(s, parent, (key) => ({
		key,
		...at,
		type,
		text,
		...(isImage ? { endsWithImage: true } : {}),
		...(chunk.messageId !== undefined ? { messageId: chunk.messageId } : {}),
		...(inHistory ? { history: true } : {}),
	}));
}

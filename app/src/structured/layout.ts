// Pure layout decisions of the structured transcript: which children of a
// sub-agent group show, when a group is open, whether the view is scrolled away
// from the latest content, and what a tool call's expanded body holds.

import { PREVIEW_MIN } from "../liveContext/toolShared.ts";
import { stoppedByUser } from "./claudeRows.ts";
import { isDone, isShellCall, resultText, stripFence } from "./toolPayload.ts";
import type { TranscriptEntry } from "./transcript.ts";
import type { JsonValue, ToolCall, ToolCallContent, ToolCallStatus } from "./types.ts";

/** A group with more children than this shows its first and last few only. */
export const GROUP_ELIDE_OVER = 8;
export const GROUP_EDGE = 3;
/** Pixels from the bottom within which the view still counts as "at the latest". */
export const PIN_THRESHOLD_PX = 80;

export interface GroupWindow<T> {
	head: T[];
	hidden: number;
	tail: T[];
}

/** First 3 + "N more" + last 3 for a long group; everything otherwise or when
 *  the user asked for all. */
export function groupWindow<T>(items: T[], showAll: boolean): GroupWindow<T> {
	if (showAll || items.length <= GROUP_ELIDE_OVER) return { head: items, hidden: 0, tail: [] };
	return {
		head: items.slice(0, GROUP_EDGE),
		hidden: items.length - 2 * GROUP_EDGE,
		tail: items.slice(-GROUP_EDGE),
	};
}

/** A group is open while its parent call runs, unless the user toggled it. */
export function isGroupOpen(override: boolean | null, status: ToolCallStatus): boolean {
	return override ?? (status === "pending" || status === "in_progress");
}

/** True when the view is scrolled up far enough that new content is out of sight. */
export function isAway(
	scrollHeight: number,
	scrollTop: number,
	clientHeight: number,
	threshold: number = PIN_THRESHOLD_PX,
): boolean {
	return scrollHeight - scrollTop - clientHeight > threshold;
}

/** Whether the view keeps following the latest content after a scroll event.
 *  Only a move by the user stops it: content that grew since our own scroll also
 *  leaves the view short of the bottom, but does not change `scrollTop` (#1151). */
export function followsAfterScroll(
	following: boolean,
	lastTop: number,
	el: { scrollHeight: number; scrollTop: number; clientHeight: number },
): boolean {
	if (!isAway(el.scrollHeight, el.scrollTop, el.clientHeight)) return true;
	return following && el.scrollTop === lastTop;
}

/** Number of turns begun strictly before each entry's index: live turn
 *  separators, the history's first user message and its turn boundaries. */
export function turnsBefore(entries: TranscriptEntry[]): number[] {
	let n = 0;
	let historyUser = false;
	return entries.map((e) => {
		const before = n;
		if (e.type === "turn" || e.type === "historyTurn" || e.type === "interrupted") n++;
		else if (!historyUser && e.type === "user" && e.history === true) {
			historyUser = true;
			n++;
		}
		return before;
	});
}

/** Tools whose Live Context row shows their text result itself, but only
 *  above PREVIEW_MIN bytes (BashRow, ReadRow). Grep and Glob rows show none. */
const SELF_SHOWING = new Set(["Bash", "PowerShell", "Read"]);

const byteLength = (s: string): number => new TextEncoder().encode(s).length;

export interface BodyParts {
	diffs: Extract<ToolCallContent, { type: "diff" }>[];
	terminals: string[];
	texts: string[];
	unknown: JsonValue[];
}

/** What a tool call's expanded body holds, in the order the view shows it. */
export function bodyParts(call: ToolCall, tool: string): BodyParts {
	const parts: BodyParts = { diffs: [], terminals: [], texts: [], unknown: [] };
	const shell = isShellCall(call, tool);
	const stopped = stoppedByUser(call) !== null;
	for (const c of call.content) {
		if (c.type === "diff") parts.diffs.push(c);
		else if (c.type === "terminal") parts.terminals.push(c.terminalId);
		else if (c.type === "unknown") parts.unknown.push(c.raw);
		else if (c.content.type === "text") {
			if (stopped) continue; // told to the model, not output
			if (shell && !isDone(call)) continue; // the description, not output
			const text = shell ? stripFence(c.content.text) : c.content.text;
			if (text === "") continue;
			// The row shows the result itself above PREVIEW_MIN: measure what it measures.
			if (SELF_SHOWING.has(tool) && isDone(call) && byteLength(resultText(call)) > PREVIEW_MIN)
				continue;
			parts.texts.push(text);
		} else parts.unknown.push(c.content as unknown as JsonValue);
	}
	return parts;
}

export const hasBody = (p: BodyParts): boolean =>
	p.diffs.length + p.terminals.length + p.texts.length + p.unknown.length > 0;

// The transcript's rows for what the agent asked of the user: permission
// dialogs, questions (#1169) and the form requests Skein declined. The docks
// read the open ones from the daemon, not from these rows.

import type { TranscriptState } from "./transcript.ts";
import { push, stamp } from "./transcriptEntries.ts";
import type { HarnessUpdate, PendingDialog, PendingQuestion, QuestionOutcome } from "./types.ts";

export type DialogEntry =
	| {
			type: "permission";
			requestId: string | number;
			dialog: PendingDialog;
			resolved: boolean;
	  }
	| {
			type: "question";
			id: string;
			question: PendingQuestion;
			/** Null while the question is open. */
			outcome: QuestionOutcome | null;
	  }
	/** `message` is the declined form's own text, untrimmed. */
	| { type: "formDeclined"; message: string };

type DialogUpdate = Extract<
	HarnessUpdate,
	{
		sessionUpdate:
			| "permission_request"
			| "permission_resolved"
			| "question_request"
			| "question_resolved"
			| "form_declined";
	}
>;

/** Mutates the state copy `applyItem` made. */
export function applyDialogUpdate(s: TranscriptState, update: DialogUpdate, nowMs: number): void {
	switch (update.sessionUpdate) {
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
		case "question_request": {
			const at = stamp(s, nowMs);
			push(s, undefined, (key) => ({
				key,
				...at,
				type: "question",
				id: update.question.id,
				question: update.question,
				outcome: null,
			}));
			return;
		}
		case "permission_resolved":
			resolvePermission(s, update.requestId);
			return;
		case "question_resolved":
			resolveQuestion(s, update.id, update.outcome);
			return;
		case "form_declined": {
			const at = stamp(s, nowMs);
			push(s, undefined, (key) => ({ key, ...at, type: "formDeclined", message: update.message }));
			return;
		}
	}
}

function resolvePermission(s: TranscriptState, requestId: string | number): void {
	s.entries = s.entries.map((e) =>
		e.type === "permission" && e.requestId === requestId && !e.resolved
			? { ...e, resolved: true }
			: e,
	);
}

function resolveQuestion(s: TranscriptState, id: string, outcome: QuestionOutcome): void {
	s.entries = s.entries.map((e) =>
		e.type === "question" && e.id === id && e.outcome === null ? { ...e, outcome } : e,
	);
}

/** The most of a declined form's message the row shows, in code points. */
export const FORM_MESSAGE_LIMIT = 200;

/** The notice for a declined form: one line of plain text. */
export function formDeclinedText(message: string): string {
	const notice = "Skein declined a form request it cannot show.";
	const chars = Array.from(message.replace(/\s+/g, " ").trim());
	if (chars.length === 0) return notice;
	const shown =
		chars.length > FORM_MESSAGE_LIMIT
			? `${chars.slice(0, FORM_MESSAGE_LIMIT).join("")}…`
			: chars.join("");
	return `${notice} ${shown}`;
}

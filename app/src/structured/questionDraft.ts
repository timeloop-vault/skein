// The half-finished answer to an agent's questions (#1169): pure edits of one
// draft, and the drafts kept while the dock is unmounted.

import type { HarnessKey } from "../daemonKeys.ts";
import type { PendingQuestion, QuestionReply } from "./types.ts";

export interface StepDraft {
	multiSelect: boolean;
	selected: string[];
	text: string;
}

export interface QuestionDraft {
	/** Index of the question on screen. */
	step: number;
	/** One per question, in the order asked. */
	steps: StepDraft[];
}

export function emptyDraft(question: PendingQuestion): QuestionDraft {
	return {
		step: 0,
		steps: question.questions.map((q) => ({
			multiSelect: q.multiSelect,
			selected: [],
			text: "",
		})),
	};
}

function editStep(
	draft: QuestionDraft,
	step: number,
	edit: (s: StepDraft) => StepDraft,
): QuestionDraft {
	return { ...draft, steps: draft.steps.map((s, i) => (i === step ? edit(s) : s)) };
}

/**
 * Single choice replaces the selection, or clears it when the label is already
 * the pick (typed text is only a note on a pick). Multi-select toggles the label.
 */
export function toggleOption(draft: QuestionDraft, step: number, label: string): QuestionDraft {
	return editStep(draft, step, (s) => {
		if (!s.multiSelect) {
			const picked = s.selected.length === 1 && s.selected[0] === label;
			return { ...s, selected: picked ? [] : [label] };
		}
		const selected = s.selected.includes(label)
			? s.selected.filter((l) => l !== label)
			: [...s.selected, label];
		return { ...s, selected };
	});
}

export function setText(draft: QuestionDraft, step: number, text: string): QuestionDraft {
	return editStep(draft, step, (s) => ({ ...s, text }));
}

export function stepAnswered(draft: QuestionDraft, step: number): boolean {
	const s = draft.steps[step];
	return s !== undefined && (s.selected.length > 0 || s.text.trim() !== "");
}

export function allAnswered(draft: QuestionDraft): boolean {
	return draft.steps.every((_, i) => stepAnswered(draft, i));
}

/** One reply per question; labels in the order the options were offered. */
export function toReplies(draft: QuestionDraft, question: PendingQuestion): QuestionReply[] {
	return question.questions.map((q, i) => {
		const s = draft.steps[i];
		const selected = q.options.map((o) => o.label).filter((l) => s?.selected.includes(l));
		const text = s?.text ?? "";
		return text.trim() === "" ? { selected } : { selected, text };
	});
}

export const DRAFT_LIMIT = 32;

/** In insertion order, the least recently written first. */
const drafts = new Map<string, QuestionDraft>();

const harnessPrefix = (harness: HarnessKey) => `${harness}\n`;

export const draftKey = (harness: HarnessKey, questionId: string) =>
	`${harnessPrefix(harness)}${questionId}`;

/** The kept draft for this call, or a new one. */
export function draftFor(harness: HarnessKey, question: PendingQuestion): QuestionDraft {
	return drafts.get(draftKey(harness, question.id)) ?? emptyDraft(question);
}

export function saveDraft(harness: HarnessKey, questionId: string, draft: QuestionDraft): void {
	const key = draftKey(harness, questionId);
	drafts.delete(key);
	drafts.set(key, draft);
	for (const oldest of drafts.keys()) {
		if (drafts.size <= DRAFT_LIMIT) break;
		drafts.delete(oldest);
	}
}

export function removeDraft(harness: HarnessKey, questionId: string): void {
	drafts.delete(draftKey(harness, questionId));
}

/** Drop this harness's drafts for calls the daemon no longer lists. */
export function pruneDrafts(harness: HarnessKey, open: readonly PendingQuestion[]): void {
	const prefix = harnessPrefix(harness);
	const live = new Set(open.map((q) => draftKey(harness, q.id)));
	for (const key of drafts.keys()) {
		if (key.startsWith(prefix) && !live.has(key)) drafts.delete(key);
	}
}

const message = (err: unknown) => (err instanceof Error ? err.message : String(err));

/** The sentence of a `<code>: <sentence>` error; anything else unchanged. */
export function errorSentence(err: unknown): string {
	return message(err).replace(/^[a-z_]+: /, "");
}

/** The daemon no longer has the question open: another client or Skein closed it. */
export function isClosedError(err: unknown): boolean {
	return /^(already_answered|unknown_request):/.test(message(err));
}

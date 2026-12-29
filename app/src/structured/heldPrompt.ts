// Type-and-hold for the structured view's prompt box (#938): Enter during a
// turn queues the message and it goes out when the turn ends, unless the turn
// was cancelled (then it returns to the box as a draft). Pure state machine;
// the UI performs the send when `shouldSend` says so and reports the result.
//
// The daemon's send gate refuses mid-turn ("not at a safe stopping point"),
// and the phase it checks comes from the transcript tail, which can lag the
// stream's `turn_ended`. A refusal therefore keeps the message queued with a
// note, and the next `phaseSafe` (phase became waiting) retries it. A refusal
// that is not lag is not retried until the phase next changes: the note says so
// and the user can unqueue (×) to edit.
//
// Pasted images (#1170) are part of the message: every state carries them beside
// the text, and they change only in a draft. While one is still being prepared
// the draft cannot be submitted, so a message never leaves without its image.
//
// A session end returns a queued message to the draft: nothing may send it to a
// later session by itself. A send already under way is left to finish, and only
// its refusal returns the text to the draft.

import { countRefusal, type PromptImage } from "./promptImages.ts";
import { turnEnd } from "./promptLogic.ts";
import { SESSION_ENDED, type TranscriptState } from "./transcript.ts";

/** What is being typed or held: the text and the pasted images. */
interface Message {
	text: string;
	images: PromptImage[];
}

export type HeldState = Message &
	/** `preparing`: pasted images not yet added; absent when none. */
	(
		| { kind: "draft"; preparing?: number }
		| { kind: "queued"; error?: string }
		/** `sessionOver`: the session ended during the send, so no retry. */
		| { kind: "sending"; sessionOver?: true }
	);

export type HeldEvent =
	| { type: "edit"; text: string }
	| { type: "addImage"; image: PromptImage }
	| { type: "removeImage"; id: string }
	| { type: "prepareStarted" }
	| { type: "prepareEnded" }
	// `canSend` false (no session, harness exited): the text stays where it is.
	| { type: "submit"; turnActive: boolean; canSend?: boolean }
	| { type: "unqueue" }
	| { type: "turnEnded"; stopReason: string }
	| { type: "phaseSafe" }
	| { type: "sessionEnded" }
	| { type: "sendResult"; ok: true }
	| { type: "sendResult"; ok: false; reason: string };

export const emptyHeld: HeldState = { kind: "draft", text: "", images: [] };

/** Whether there is anything to send: an image alone is a message. */
export function hasContent({ text, images }: HeldState): boolean {
	return text.trim() !== "" || images.length > 0;
}

export function preparingCount(state: HeldState): number {
	return state.kind === "draft" ? (state.preparing ?? 0) : 0;
}

/** Whether a submit would take the message: a draft with something in it and no
 *  image still on its way. */
export function canSubmit(state: HeldState): boolean {
	return state.kind === "draft" && hasContent(state) && preparingCount(state) === 0;
}

export function reduceHeld(state: HeldState, event: HeldEvent): HeldState {
	const { text, images } = state;
	const draft: HeldState = { kind: "draft", text, images };
	const sending: HeldState = { kind: "sending", text, images };
	switch (event.type) {
		case "edit":
			return state.kind === "draft" ? { ...state, text: event.text } : state;
		case "addImage":
			return state.kind === "draft" && countRefusal(images.length) === null
				? { ...state, images: [...images, event.image] }
				: state;
		case "removeImage":
			return state.kind === "draft" && images.some((i) => i.id === event.id)
				? { ...state, images: images.filter((i) => i.id !== event.id) }
				: state;
		case "prepareStarted": {
			const preparing = preparingCount(state);
			return state.kind === "draft" && countRefusal(images.length + preparing) === null
				? { ...state, preparing: preparing + 1 }
				: state;
		}
		case "prepareEnded": {
			const preparing = preparingCount(state);
			if (preparing === 0) return state;
			return preparing === 1 ? draft : { kind: "draft", text, images, preparing: preparing - 1 };
		}
		case "submit":
			if (!canSubmit(state) || event.canSend === false) return state;
			return event.turnActive ? { kind: "queued", text, images } : sending;
		case "unqueue":
			return state.kind === "queued" ? draft : state;
		case "turnEnded":
			if (state.kind !== "queued") return state;
			return event.stopReason === "cancelled" || event.stopReason === SESSION_ENDED
				? draft
				: sending;
		case "phaseSafe":
			// Only a message that was refused is retried: a queued one with no
			// error still waits for its turn to end.
			return state.kind === "queued" && state.error !== undefined ? sending : state;
		case "sessionEnded":
			if (state.kind === "queued") return draft;
			return state.kind === "sending" ? { ...state, sessionOver: true } : state;
		case "sendResult":
			if (state.kind !== "sending") return state;
			if (event.ok) return emptyHeld;
			return state.sessionOver ? draft : { kind: "queued", text, images, error: event.reason };
	}
}

/** True when the UI should call the send now (state just entered `sending`). */
export function shouldSend(prev: HeldState, next: HeldState): boolean {
	return next.kind === "sending" && prev.kind !== "sending";
}

/** The part of the transcript that drives the hold. */
export type StreamMarks = Pick<TranscriptState, "turnActive" | "lastStopReason" | "sessionEnds">;

/** The events one render's change of the transcript means, in the order to
 *  apply them: a session end first, so that `turnEnded` finds a draft and
 *  sends nothing. */
export function streamEvents(prev: StreamMarks, next: StreamMarks): HeldEvent[] {
	const events: HeldEvent[] = [];
	if (next.sessionEnds !== prev.sessionEnds) events.push({ type: "sessionEnded" });
	const reason = turnEnd(prev.turnActive, next.turnActive, next.lastStopReason);
	if (reason !== null) events.push({ type: "turnEnded", stopReason: reason });
	return events;
}

/** The notice for a message that `event` took back, else null. Unqueue aside,
 *  only a session end or a cancelled turn does that. */
export function returnNotice(prev: HeldState, next: HeldState, event: HeldEvent): string | null {
	if (prev.kind === "draft" || next.kind !== "draft" || event.type === "unqueue") return null;
	// An accepted send empties the box: nothing was taken back.
	if (event.type === "sendResult" && event.ok) return null;
	return event.type === "turnEnded" && event.stopReason !== SESSION_ENDED
		? "Turn cancelled · queued message kept as a draft"
		: "session ended · message kept as a draft";
}

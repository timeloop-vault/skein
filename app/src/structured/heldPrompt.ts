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
// A session end returns a queued message to the draft: nothing may send it to a
// later session by itself. A send already under way is left to finish, and only
// its refusal returns the text to the draft.

import { turnEnd } from "./promptLogic.ts";
import { SESSION_ENDED, type TranscriptState } from "./transcript.ts";

export type HeldState =
	| { kind: "draft"; text: string }
	| { kind: "queued"; text: string; error?: string }
	/** `sessionOver`: the session ended during the send, so no retry. */
	| { kind: "sending"; text: string; sessionOver?: true };

export type HeldEvent =
	| { type: "edit"; text: string }
	// `canSend` false (no session, harness exited): the text stays where it is.
	| { type: "submit"; turnActive: boolean; canSend?: boolean }
	| { type: "unqueue" }
	| { type: "turnEnded"; stopReason: string }
	| { type: "phaseSafe" }
	| { type: "sessionEnded" }
	| { type: "sendResult"; ok: true }
	| { type: "sendResult"; ok: false; reason: string };

export const emptyHeld: HeldState = { kind: "draft", text: "" };

export function reduceHeld(state: HeldState, event: HeldEvent): HeldState {
	switch (event.type) {
		case "edit":
			return state.kind === "draft" ? { kind: "draft", text: event.text } : state;
		case "submit":
			if (state.kind !== "draft" || state.text.trim() === "" || event.canSend === false)
				return state;
			return event.turnActive
				? { kind: "queued", text: state.text }
				: { kind: "sending", text: state.text };
		case "unqueue":
			return state.kind === "queued" ? { kind: "draft", text: state.text } : state;
		case "turnEnded":
			if (state.kind !== "queued") return state;
			return event.stopReason === "cancelled" || event.stopReason === SESSION_ENDED
				? { kind: "draft", text: state.text }
				: { kind: "sending", text: state.text };
		case "phaseSafe":
			// Only a message that was refused is retried: a queued one with no
			// error still waits for its turn to end.
			return state.kind === "queued" && state.error !== undefined
				? { kind: "sending", text: state.text }
				: state;
		case "sessionEnded":
			if (state.kind === "queued") return { kind: "draft", text: state.text };
			return state.kind === "sending" ? { ...state, sessionOver: true } : state;
		case "sendResult":
			if (state.kind !== "sending") return state;
			if (event.ok) return emptyHeld;
			return state.sessionOver
				? { kind: "draft", text: state.text }
				: { kind: "queued", text: state.text, error: event.reason };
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

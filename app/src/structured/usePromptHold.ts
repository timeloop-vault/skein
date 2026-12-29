// Wires the held-prompt state machine (heldPrompt.ts) to the transcript, the
// harness phase and the daemon's send (#938). The send is triggered in one
// place: `apply`, when an event moves the state into `sending`.

import { useCallback, useEffect, useRef, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { sendPrompt } from "../harnessInputSend.ts";
import {
	emptyHeld,
	type HeldEvent,
	type HeldState,
	hasContent,
	preparingCount,
	reduceHeld,
	returnNotice,
	type StreamMarks,
	shouldSend,
	streamEvents,
} from "./heldPrompt.ts";
import { countRefusal, LOCKED_REFUSAL, type PromptImage } from "./promptImages.ts";
import { isSafePhase } from "./promptLogic.ts";

export interface PromptHold {
	held: HeldState;
	/** Set when a cancelled turn or a session end handed the message back as a
	 *  draft, or when it cannot be sent yet. */
	notice: string | null;
	edit: (text: string) => void;
	/** The state as of now, ahead of the render (a paste reads it). */
	current: () => HeldState;
	/** One pasted image is being prepared; submit waits for `prepareEnded`. */
	prepareStarted: () => void;
	prepareEnded: () => void;
	/** Sets the notice instead when the image can't be taken. */
	addImage: (image: PromptImage) => void;
	removeImage: (id: string) => void;
	/** Show why something was not done (a refused paste). */
	showNotice: (text: string) => void;
	/** Enter: send now, or queue when a turn is running. */
	submit: (canSend?: boolean) => void;
	unqueue: () => void;
	dismissNotice: () => void;
}

export function usePromptHold(
	harnessKey: HarnessKey,
	turnActive: boolean,
	lastStopReason: string | null,
	phase: string | undefined,
	sessionEnds: number,
): PromptHold {
	const [held, setHeld] = useState<HeldState>(emptyHeld);
	const [notice, setNotice] = useState<string | null>(null);
	const ref = useRef<HeldState>(emptyHeld);
	const turnActiveRef = useRef(turnActive);
	turnActiveRef.current = turnActive;

	const apply = useCallback(
		(event: HeldEvent) => {
			const prev = ref.current;
			const next = reduceHeld(prev, event);
			if (next === prev) return;
			ref.current = next;
			setHeld(next);
			const returned = returnNotice(prev, next, event);
			if (returned !== null) setNotice(returned);
			// The box is editable again, so "can't add images now" is no longer true.
			else if (prev.kind !== "draft" && next.kind === "draft")
				setNotice((n) => (n === LOCKED_REFUSAL ? null : n));
			if (shouldSend(prev, next)) {
				sendPrompt(harnessKey, next.text, next.images)
					.then((r) =>
						apply(
							r.ok
								? { type: "sendResult", ok: true }
								: { type: "sendResult", ok: false, reason: r.reason },
						),
					)
					.catch((err: unknown) =>
						apply({
							type: "sendResult",
							ok: false,
							reason: err instanceof Error ? err.message : String(err),
						}),
					);
			}
		},
		[harnessKey],
	);

	// A session ended, or the turn did: send what was queued, or keep it as a
	// draft. Declared before the phase effect, which can run in the same commit
	// and must find a draft after a session end, not a message to retry.
	const seen = useRef<StreamMarks>({ turnActive, lastStopReason, sessionEnds });
	useEffect(() => {
		const next = { turnActive, lastStopReason, sessionEnds };
		const events = streamEvents(seen.current, next);
		seen.current = next;
		for (const event of events) apply(event);
	}, [turnActive, lastStopReason, sessionEnds, apply]);

	// The daemon's phase can lag the stream: a refused message retries when it
	// reaches a safe phase.
	useEffect(() => {
		if (isSafePhase(phase)) apply({ type: "phaseSafe" });
	}, [phase, apply]);

	return {
		held,
		notice,
		edit: useCallback(
			(text: string) => {
				setNotice(null);
				apply({ type: "edit", text });
			},
			[apply],
		),
		current: useCallback(() => ref.current, []),
		prepareStarted: useCallback(() => apply({ type: "prepareStarted" }), [apply]),
		prepareEnded: useCallback(() => apply({ type: "prepareEnded" }), [apply]),
		addImage: useCallback(
			(image: PromptImage) => {
				const h = ref.current;
				const refused = h.kind === "draft" ? countRefusal(h.images.length) : LOCKED_REFUSAL;
				if (refused !== null) setNotice(refused);
				else apply({ type: "addImage", image });
			},
			[apply],
		),
		removeImage: useCallback(
			(id: string) => {
				setNotice(null);
				apply({ type: "removeImage", id });
			},
			[apply],
		),
		showNotice: useCallback((text: string) => setNotice(text), []),
		submit: useCallback(
			(canSend = true) => {
				const h = ref.current;
				// Not a submit yet: a refusal notice stays up.
				if (preparingCount(h) > 0) return;
				const drafting = h.kind === "draft" && hasContent(h);
				setNotice(!canSend && drafting ? "Can't send yet · the message is kept as a draft" : null);
				apply({ type: "submit", turnActive: turnActiveRef.current, canSend });
			},
			[apply],
		),
		unqueue: useCallback(() => apply({ type: "unqueue" }), [apply]),
		dismissNotice: useCallback(() => setNotice(null), []),
	};
}

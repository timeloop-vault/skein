// Wires the held-prompt state machine (heldPrompt.ts) to the transcript, the
// harness phase and the daemon's send (#938). The send is triggered in one
// place: `apply`, when an event moves the state into `sending`.

import { useCallback, useEffect, useRef, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { sendPrompt } from "../harnessInputSend.ts";
import { emptyHeld, type HeldEvent, type HeldState, reduceHeld, shouldSend } from "./heldPrompt.ts";
import { isSafePhase, turnEnd } from "./promptLogic.ts";
import { SESSION_ENDED } from "./transcript.ts";

export interface PromptHold {
	held: HeldState;
	/** Set when a cancelled turn handed the queued message back as a draft. */
	notice: string | null;
	edit: (text: string) => void;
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
			if (event.type === "turnEnded" && prev.kind === "queued" && next.kind === "draft") {
				setNotice(
					event.stopReason === SESSION_ENDED
						? "session ended · message kept as a draft"
						: "Turn cancelled · queued message kept as a draft",
				);
			}
			if (shouldSend(prev, next)) {
				sendPrompt(harnessKey, next.text)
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

	// The turn ended in the stream: send what was queued (or keep it as a draft).
	const wasActive = useRef(turnActive);
	useEffect(() => {
		const reason = turnEnd(wasActive.current, turnActive, lastStopReason);
		wasActive.current = turnActive;
		if (reason !== null) apply({ type: "turnEnded", stopReason: reason });
	}, [turnActive, lastStopReason, apply]);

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
		submit: useCallback(
			(canSend = true) => {
				const h = ref.current;
				const drafting = h.kind === "draft" && h.text.trim() !== "";
				setNotice(!canSend && drafting ? "Can't send yet · the message is kept as a draft" : null);
				apply({ type: "submit", turnActive: turnActiveRef.current, canSend });
			},
			[apply],
		),
		unqueue: useCallback(() => apply({ type: "unqueue" }), [apply]),
		dismissNotice: useCallback(() => setNotice(null), []),
	};
}

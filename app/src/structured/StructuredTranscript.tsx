// The structured harness's transcript: the entries in order, pinned to the
// latest content while the user is at the bottom, with a "latest" pill when
// they have scrolled up. Never blank: no session, a failed attach and the
// ended session each say so.
//
// A fresh attach starts at the bottom (the prototype's "just reloaded starts
// at the top" is not followed: the replay is usually the tail of a long
// conversation, and the latest turn is what the user came for).

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { followsAfterScroll, turnsBefore } from "./layout.ts";
import { TranscriptContext } from "./TranscriptContext.ts";
import { TranscriptEntryView } from "./TranscriptEntryView.tsx";
import { TrustCard } from "./TrustCard.tsx";
import { restartedText, type TranscriptState } from "./transcript.ts";
import "./transcript.css";

interface Props {
	harness: HarnessKey;
	state: TranscriptState;
	error: string | null;
	cwd: string;
	/** The pane is on screen; a hidden one has no layout, so it re-pins on reveal. */
	visible: boolean;
}

function emptyText(state: TranscriptState): string {
	if (state.sessionId === null && state.phase === "replaying") return "connecting to the session…";
	if (state.sessionId === null) return "no session yet · the harness is starting";
	return state.running ? "no messages yet" : "no messages in this session";
}

/** Returns the resulting `scrollTop`. */
function scrollToEnd(el: HTMLElement): number {
	el.scrollTop = el.scrollHeight;
	return el.scrollTop;
}

export const StructuredTranscript = ({ harness, state, error, cwd, visible }: Props) => {
	const scrollRef = useRef<HTMLDivElement | null>(null);
	const pinned = useRef(true);
	/** `scrollTop` after the last scroll, ours or the user's. */
	const lastTop = useRef(0);
	const [away, setAway] = useState(false);
	const ctx = useMemo(() => ({ state, cwd }), [state, cwd]);
	const turns = useMemo(() => turnsBefore(state.entries), [state.entries]);

	// Follow new content while pinned. Runs on every state change, not only on
	// new entries: streaming text grows the last entry in place.
	// biome-ignore lint/correctness/useExhaustiveDependencies: `state` is the trigger
	useLayoutEffect(() => {
		const el = scrollRef.current;
		if (el && pinned.current) lastTop.current = scrollToEnd(el);
	}, [state]);

	// Content that streamed while the pane was display:none is laid out only
	// now: follow it to the bottom again if the user had been at the bottom.
	useLayoutEffect(() => {
		const el = scrollRef.current;
		if (visible && el && pinned.current) lastTop.current = scrollToEnd(el);
	}, [visible]);

	// The permission dock and a growing prompt box take height from the transcript
	// without a state change or a scroll event. The content's own size is not
	// watched: expanding a row must not move it.
	useEffect(() => {
		const el = scrollRef.current;
		if (!el) return;
		const observer = new ResizeObserver(() => {
			if (pinned.current) lastTop.current = scrollToEnd(el);
		});
		observer.observe(el);
		return () => observer.disconnect();
	}, []);

	const onScroll = () => {
		const el = scrollRef.current;
		if (!el) return;
		pinned.current = followsAfterScroll(pinned.current, lastTop.current, el);
		lastTop.current = el.scrollTop;
		setAway(!pinned.current);
	};
	const toLatest = () => {
		const el = scrollRef.current;
		if (!el) return;
		// Not smooth: the steps on the way would read as the user's own scrolling.
		pinned.current = true;
		lastTop.current = scrollToEnd(el);
	};

	const hasContent = state.entries.length > 0 || state.restarted;
	return (
		<div className="sv-tr-wrap">
			<div className="sv-transcript" ref={scrollRef} onScroll={onScroll}>
				<TranscriptContext.Provider value={ctx}>
					<div className="sv-transcript-inner">
						{error ? (
							<div className="sv-banner err">could not attach to the session: {error}</div>
						) : null}
						{state.restarted ? (
							<div className="sv-replaydiv">
								<span className="sv-ts-line" />
								<span className="sv-ts-text">{restartedText(state)}</span>
								<span className="sv-ts-line" />
							</div>
						) : null}
						{state.entries.map((e, i) => (
							<TranscriptEntryView key={e.key} entry={e} replayedTurns={turns[i] ?? 0} />
						))}
						{!hasContent && !error && state.startFailure === null ? (
							<div className="sv-empty">{emptyText(state)}</div>
						) : null}
						{state.ended !== null ? (
							<div className="sv-banner">session ended: {state.ended}</div>
						) : null}
						{state.startFailure === null ? null : state.startFailureCode !== null ? (
							<TrustCard
								harness={harness}
								message={state.startFailure}
								code={state.startFailureCode}
							/>
						) : (
							<div className="sv-banner err sv-startfail" role="alert">
								<div>The session did not start.</div>
								<div>{state.startFailure}</div>
								<div>Use Restart harness to try again.</div>
							</div>
						)}
					</div>
				</TranscriptContext.Provider>
			</div>
			{away ? (
				<button type="button" className="sv-latest" onClick={toLatest}>
					↓ latest
				</button>
			) : null}
		</div>
	);
};

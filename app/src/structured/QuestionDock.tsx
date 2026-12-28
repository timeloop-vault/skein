// The oldest open question call of the agent, one question at a time, docked
// above the prompt box (#1169).

import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { asDaemonId, type HarnessKey, harnessKey } from "../daemonKeys.ts";
import {
	answerStructuredQuestion,
	listStructuredQuestions,
	onStructuredQuestionsChanged,
} from "./api.ts";
import { QuestionStep } from "./QuestionStep.tsx";
import {
	allAnswered,
	draftFor,
	draftKey,
	errorSentence,
	isClosedError,
	pruneDrafts,
	type QuestionDraft,
	removeDraft,
	saveDraft,
	setText,
	stepAnswered,
	toggleOption,
	toReplies,
} from "./questionDraft.ts";
import type { PendingQuestion, QuestionAnswer } from "./types.ts";
import "./permission.css";
import "./question.css";

export const QuestionDock = ({ harness }: { harness: HarnessKey }) => {
	const [calls, setCalls] = useState<PendingQuestion[]>([]);
	const [busy, setBusy] = useState(false);
	const [loadError, setLoadError] = useState<string | null>(null);
	// Kept apart from `loadError`: the reload after an answer must not clear it.
	const [failure, setFailure] = useState<{ key: string; text: string } | null>(null);
	// The draft lives in `questionDraft.ts`; this redraws after a write to it.
	const [, redraw] = useReducer((n: number) => n + 1, 0);

	const latest = useRef(0);

	// Only the newest request's answer is applied: an older list that resolves
	// late must not overwrite a newer one.
	const reload = useCallback(async () => {
		const mine = ++latest.current;
		try {
			const list = await listStructuredQuestions(harness);
			if (mine !== latest.current) return;
			pruneDrafts(harness, list);
			setCalls([...list].sort((a, b) => a.openedAtMs - b.openedAtMs));
			setLoadError(null);
		} catch (err) {
			if (mine === latest.current) setLoadError(errorSentence(err));
		}
	}, [harness]);

	useEffect(() => {
		let cancelled = false;
		let unlisten: (() => void) | undefined;
		void reload();
		onStructuredQuestionsChanged((p) => {
			// The event names the daemon and the bare ids; two daemons can share an id.
			if (harnessKey(asDaemonId(p.daemon), p.harnessId) === harness) void reload();
		})
			.then((un) => {
				if (cancelled) un();
				else unlisten = un;
			})
			.catch(() => {});
		return () => {
			cancelled = true;
			unlisten?.();
		};
	}, [harness, reload]);

	const call = calls[0];
	if (!call) return loadError ? <div className="sv-perm-err">{loadError}</div> : null;

	const key = draftKey(harness, call.id);
	const draft = draftFor(harness, call);
	const { step } = draft;
	const count = call.questions.length;
	const item = call.questions[step];
	const stepDraft = draft.steps[step];
	const last = step >= count - 1;
	const error = failure?.key === key ? failure.text : loadError;

	const update = (next: QuestionDraft) => {
		saveDraft(harness, call.id, next);
		redraw();
	};

	const close = () => {
		removeDraft(harness, call.id);
		setCalls((list) => list.filter((c) => c.id !== call.id));
	};

	const send = async (outcome: QuestionAnswer) => {
		if (busy) return;
		setBusy(true);
		setFailure(null);
		try {
			await answerStructuredQuestion(harness, call.id, outcome);
			close();
		} catch (err) {
			if (isClosedError(err)) close();
			else setFailure({ key, text: errorSentence(err) });
		}
		await reload();
		setBusy(false);
	};

	return (
		<div className="sv-perm sv-q" key={key}>
			<div className="sv-perm-head">
				<span className="sv-perm-glyph">?</span>
				<span className="sv-perm-label">question</span>
				{calls.length > 1 ? (
					<span className="sv-perm-queue">+{calls.length - 1} more waiting</span>
				) : null}
				<span className="sv-q-who">{call.agentType ?? "main session"}</span>
			</div>
			{item && stepDraft ? (
				<QuestionStep
					key={step}
					item={item}
					draft={stepDraft}
					progress={count > 1 ? `Question ${step + 1} of ${count}` : null}
					onToggle={(label) => update(toggleOption(draft, step, label))}
					onText={(text) => update(setText(draft, step, text))}
				/>
			) : null}
			<div className="sv-perm-opts">
				{step > 0 ? (
					<button
						type="button"
						className="sv-opt"
						disabled={busy}
						onClick={() => update({ ...draft, step: step - 1 })}
					>
						Back
					</button>
				) : null}
				{/* Keyed apart so that focus on Next does not carry over to Submit. */}
				{last ? (
					<button
						key="submit"
						type="button"
						className="sv-opt allow-once"
						disabled={busy || !allAnswered(draft)}
						onClick={(e) => {
							// The second click of a double click on Next lands here.
							if (e.detail > 1) return;
							void send({ outcome: "answered", answers: toReplies(draft, call) });
						}}
					>
						Submit
					</button>
				) : (
					<button
						key="next"
						type="button"
						className="sv-opt allow-once"
						disabled={busy || !stepAnswered(draft, step)}
						onClick={() => update({ ...draft, step: step + 1 })}
					>
						Next
					</button>
				)}
				<span className="sv-q-grow" />
				<button
					type="button"
					className="sv-opt reject"
					disabled={busy}
					onClick={() => void send({ outcome: "declined" })}
				>
					Decline
				</button>
			</div>
			{error ? <div className="sv-perm-err">{error}</div> : null}
		</div>
	);
};

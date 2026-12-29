// The structured view's prompt box (#938): multiline input, slash completion,
// send, cancel and type-and-hold (a message typed mid-turn is queued and goes
// out when the turn ends, see heldPrompt.ts).

import { type KeyboardEvent, useLayoutEffect, useRef, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { useHarnessActivity } from "../useHarnessActivity.ts";
import { cancelStructuredTurn } from "./api.ts";
import { canSubmit, preparingCount } from "./heldPrompt.ts";
import { ImageStrip } from "./ImageStrip.tsx";
import { isSlashInput, slashMatches } from "./promptLogic.ts";
import type { TranscriptState } from "./transcript.ts";
import type { AvailableCommand } from "./types.ts";
import { useImagePaste } from "./useImagePaste.ts";
import { usePromptHold } from "./usePromptHold.ts";
import "./prompt.css";

interface Props {
	harnessKey: HarnessKey;
	state: TranscriptState;
}

const errText = (err: unknown) => (err instanceof Error ? err.message : String(err));

export const PromptBox = ({ harnessKey, state }: Props) => {
	const activity = useHarnessActivity(harnessKey);
	const phase = activity?.phase;
	const hold = usePromptHold(
		harnessKey,
		state.turnActive,
		state.lastStopReason,
		phase,
		state.sessionEnds,
	);
	const [popClosed, setPopClosed] = useState(false);
	const [active, setActive] = useState(0);
	const [cancelError, setCancelError] = useState<string | null>(null);
	const area = useRef<HTMLTextAreaElement>(null);
	const { held } = hold;
	const onPaste = useImagePaste(hold);

	const busy = state.turnActive;
	const disabledHint =
		phase === "exited"
			? "The harness has exited."
			: state.ended !== null
				? "The session has ended."
				: state.sessionId === null
					? "No session yet."
					: null;
	const locked = held.kind !== "draft";
	const matches = !locked && !disabledHint ? slashMatches(held.text, state.availableCommands) : [];
	const popOpen = !locked && !disabledHint && isSlashInput(held.text) && !popClosed;
	const sel = Math.min(active, Math.max(matches.length - 1, 0));

	// Auto-grow from 1 to 8 lines; never below one row.
	// biome-ignore lint/correctness/useExhaustiveDependencies: re-measure when the text changes
	useLayoutEffect(() => {
		const el = area.current;
		if (!el) return;
		el.style.height = "auto";
		el.style.height = `${Math.max(19, Math.min(el.scrollHeight, 8 * 19 + 2))}px`;
	}, [held.text]);

	const change = (v: string) => {
		hold.edit(v);
		setPopClosed(false);
		setActive(0);
	};
	const pick = (c: AvailableCommand) => {
		change(`/${c.name} `);
		area.current?.focus();
	};
	const cancel = () => {
		setCancelError(null);
		cancelStructuredTurn(harnessKey).catch((e: unknown) => setCancelError(errText(e)));
	};

	const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
		if (popOpen) {
			if (e.key === "ArrowDown" || e.key === "ArrowUp") {
				e.preventDefault();
				const n = matches.length || 1;
				setActive((sel + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
				return;
			}
			const chosen = matches[sel];
			if ((e.key === "Enter" || e.key === "Tab") && !e.shiftKey && chosen) {
				e.preventDefault();
				pick(chosen.command);
				return;
			}
			if (e.key === "Escape") {
				e.preventDefault();
				setPopClosed(true);
				return;
			}
		}
		if (e.key === "Escape" && busy) {
			e.preventDefault();
			cancel();
			return;
		}
		if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
			e.preventDefault();
			hold.submit(disabledHint === null);
		}
	};

	const hint = disabledHint
		? disabledHint
		: held.kind === "queued"
			? "queued · sends when the turn ends"
			: held.kind === "sending"
				? "sending…"
				: busy
					? "Enter queue · Esc cancel turn"
					: "Enter send · Shift+Enter newline";
	const refusal = held.kind === "queued" ? held.error : undefined;
	// A locked box takes no typing; it is empty when only images were queued.
	const placeholder = locked
		? ""
		: busy
			? "Type the next message"
			: "Message claude · / for commands";

	return (
		<div className="sv-pwrap">
			{hold.notice ? (
				<div className="sv-notice">
					<span>{hold.notice}</span>
					<button type="button" className="sv-x" onClick={hold.dismissNotice} title="Dismiss">
						×
					</button>
				</div>
			) : null}
			{refusal ? (
				<div className="sv-notice">
					Not sent: {refusal} · retries when the harness is ready · × to edit
				</div>
			) : null}
			{cancelError ? <div className="sv-notice">Cancel failed: {cancelError}</div> : null}
			<div className="sv-pbox">
				{popOpen ? (
					<div className="sv-slash">
						<div className="sv-slash-head">commands · {matches.length}</div>
						{matches.length === 0 ? (
							<div className="sv-slash-empty">no command matches</div>
						) : (
							<div className="sv-slash-list">
								{matches.map((m, i) => (
									<div
										key={m.command.name}
										ref={i === sel ? (el) => el?.scrollIntoView?.({ block: "nearest" }) : undefined}
										className={`sv-sl${i === sel ? " on" : ""}`}
										onMouseDown={(e) => {
											e.preventDefault();
											pick(m.command);
										}}
									>
										<span className="sv-sl-name">
											/{m.command.name.slice(0, m.at)}
											<b>{m.command.name.slice(m.at, m.at + m.len)}</b>
											{m.command.name.slice(m.at + m.len)}
										</span>
										<span className="sv-sl-desc">{m.command.description}</span>
										{m.command.inputHint ? (
											<span className="sv-sl-hint">{m.command.inputHint}</span>
										) : null}
									</div>
								))}
							</div>
						)}
					</div>
				) : null}
				<ImageStrip
					images={held.images}
					preparing={preparingCount(held)}
					onRemove={held.kind === "draft" ? hold.removeImage : null}
				/>
				<div className="sv-pin">
					<textarea
						ref={area}
						className="sv-ta"
						rows={1}
						value={held.text}
						placeholder={placeholder}
						onChange={(e) => change(e.target.value)}
						onKeyDown={onKeyDown}
						onPaste={onPaste}
						readOnly={locked}
						spellCheck={false}
					/>
					{held.kind === "queued" ? (
						<>
							<span className="sv-queued">queued</span>
							<button type="button" className="sv-qx" onClick={hold.unqueue} title="Unqueue">
								×
							</button>
						</>
					) : null}
				</div>
				<div className="sv-pfoot">
					<span className="sv-grow" />
					{phase === "permission" ? (
						<span className="sv-phint perm">
							waiting on the {activity?.question ? "question" : "permission"} above
						</span>
					) : null}
					<span className="sv-phint">{hint}</span>
					{busy ? (
						<button type="button" className="sv-send cancel" onClick={cancel}>
							<span className="sv-stop">■</span> Cancel
						</button>
					) : (
						<button
							type="button"
							className="sv-send"
							disabled={disabledHint !== null || !canSubmit(held)}
							onClick={() => hold.submit(disabledHint === null)}
						>
							Send
						</button>
					)}
				</div>
			</div>
		</div>
	);
};

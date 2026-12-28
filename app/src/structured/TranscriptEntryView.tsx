// One transcript entry: the row for each entry type. Tool calls are
// ToolCallView; the rest are this view's own rows (sv-row, the Live Context
// grid at a 46px time column).

import { type ReactNode, useContext, useState } from "react";
import { ResultPreview } from "../liveContext/ResultPreview.tsx";
import { formatClock, formatDuration } from "../liveContext/Row.tsx";
import { ProseView } from "./ProseView.tsx";
import { droppedOptionText } from "./sessionOptions.ts";
import { ToolCallView } from "./ToolCallView.tsx";
import { TranscriptContext } from "./TranscriptContext.ts";
import type { TranscriptEntry } from "./transcript.ts";
import { formDeclinedText } from "./transcriptDialogs.ts";

type Of<T extends TranscriptEntry["type"]> = Extract<TranscriptEntry, { type: T }>;

const PLAN_MARK = { completed: "✓", in_progress: "▸", pending: "○" } as const;

const onKey = (fn: () => void) => (e: { key: string; preventDefault: () => void }) => {
	if (e.key === "Enter" || e.key === " ") {
		e.preventDefault();
		fn();
	}
};

/** A row that toggles an expanded part, as the prototype's thought/plan/unknown rows do. */
const Toggle = ({
	cls,
	entry,
	glyph,
	right,
	children,
	body,
}: {
	cls: string;
	entry: TranscriptEntry;
	glyph: string;
	right?: ReactNode;
	children: ReactNode;
	body: ReactNode;
}) => {
	const [open, setOpen] = useState(false);
	const toggle = () => setOpen(!open);
	return (
		<div className="sv-call">
			<div
				className={`sv-row ${cls} clickable`}
				role="button"
				tabIndex={0}
				aria-expanded={open}
				onClick={toggle}
				onKeyDown={onKey(toggle)}
			>
				<span className="sv-time">{formatClock(entry.atMs ?? 0)}</span>
				<span className="sv-glyph">{glyph}</span>
				<span className="sv-gist">
					<span className="sv-chev">{open ? "▾" : "▸"}</span>
					{children}
				</span>
				<span className="sv-right">{right}</span>
			</div>
			{open ? <div className="sv-expanded">{body}</div> : null}
		</div>
	);
};

const Plain = ({
	cls,
	entry,
	glyph,
	children,
}: {
	cls: string;
	entry: TranscriptEntry;
	glyph: string;
	children: ReactNode;
}) => (
	<div className={`sv-row ${cls}`}>
		<span className="sv-time">{formatClock(entry.atMs ?? 0)}</span>
		<span className="sv-glyph">{glyph}</span>
		<span className="sv-gist">{children}</span>
		<span className="sv-right" />
	</div>
);

const Divider = ({ text, cls = "" }: { text: string; cls?: string }) => (
	<div className={`sv-replaydiv ${cls}`}>
		<span className="sv-ts-line" />
		<span className="sv-ts-text">{text}</span>
		<span className="sv-ts-line" />
	</div>
);

const TurnSep = ({ e }: { e: Of<"turn"> }) => {
	const bad = e.stopReason === "error" || e.stopReason === "refusal";
	const parts = [e.stopReason];
	if (e.durationMs !== undefined) parts.push(formatDuration(e.durationMs));
	if (e.toolCount > 0) parts.push(`${e.toolCount} tool ${e.toolCount === 1 ? "call" : "calls"}`);
	const cls = e.stopReason === "cancelled" ? " cancelled" : bad ? " bad" : "";
	return (
		<div className={`sv-turnsep${cls}`}>
			<span className="sv-ts-line" />
			<span className="sv-ts-text">{parts.join(" · ")}</span>
			<span className="sv-ts-line" />
		</div>
	);
};

/** Worded at render, so it uses the latest option names. */
const OptionDroppedRow = ({ e }: { e: Of<"optionDropped"> }) => {
	const { state } = useContext(TranscriptContext);
	return (
		<Plain cls="k-mode" entry={e} glyph="·">
			{droppedOptionText(e.notice, state.configOptions)}
		</Plain>
	);
};

export const TranscriptEntryView = ({
	entry,
	nested = false,
	replayedTurns = 0,
}: {
	entry: TranscriptEntry;
	/** Inside a sub-agent group: agent messages shrink to one dim line. */
	nested?: boolean;
	/** For the replay divider: how many turns were replayed before it. */
	replayedTurns?: number;
}) => {
	switch (entry.type) {
		case "user":
			return (
				<div className="sv-row k-user">
					<span className="sv-time">{formatClock(entry.atMs ?? 0)}</span>
					<span className="sv-glyph">›</span>
					<span className="sv-gist sv-usertext">{entry.text}</span>
					<span className="sv-right" />
				</div>
			);
		case "agent":
			if (nested) {
				return (
					<div className="sv-nested">
						<Plain cls="k-nested" entry={entry} glyph="·">
							<span className="sv-dim">{entry.text}</span>
						</Plain>
					</div>
				);
			}
			return (
				<div className="sv-msg">
					<span className="sv-time sv-msgtime">{formatClock(entry.atMs ?? 0)}</span>
					<span className="sv-glyph" />
					<ProseView text={entry.text} />
				</div>
			);
		case "thought":
			return (
				<Toggle
					cls="k-thought"
					entry={entry}
					glyph="✦"
					body={<div className="sv-thoughttext">{entry.text}</div>}
				>
					thought
				</Toggle>
			);
		case "tool":
			return (
				<ToolCallView toolCallId={entry.toolCallId} {...(entry.atMs ? { atMs: entry.atMs } : {})} />
			);
		case "plan": {
			const done = entry.entries.filter((p) => p.status === "completed").length;
			return (
				<Toggle
					cls="k-plan"
					entry={entry}
					glyph="☰"
					body={
						<ul className="sv-planlist">
							{entry.entries.map((p, i) => (
								<li key={i} className={`sv-pl-${p.status}`}>
									<span className="sv-plmark">{PLAN_MARK[p.status]}</span>
									<span>{p.content}</span>
								</li>
							))}
						</ul>
					}
				>
					<span className="sv-tool">plan updated · </span>
					<span className="sv-target">
						{done}/{entry.entries.length} done
					</span>
				</Toggle>
			);
		}
		case "mode":
			return (
				<Plain cls="k-mode" entry={entry} glyph="⏵">
					mode · {entry.modeId}
				</Plain>
			);
		case "permission": {
			const what = entry.dialog.title ?? entry.dialog.toolName ?? "tool call";
			return (
				<Plain cls={`k-perm${entry.resolved ? " resolved" : " pending"}`} entry={entry} glyph="!">
					<span className="sv-tool">permission · </span>
					<span className={entry.resolved ? "sv-target" : "sv-perm-wait"}>
						{what} · {entry.resolved ? "answered" : "waiting for you"}
					</span>
					{entry.dialog.agentType ? (
						<span className="sv-dim"> · {entry.dialog.agentType}</span>
					) : null}
				</Plain>
			);
		}
		case "question": {
			const first = entry.question.questions[0];
			const more = entry.question.questions.length - 1;
			return (
				<Plain cls={`k-perm${entry.outcome ? " resolved" : " pending"}`} entry={entry} glyph="?">
					<span className="sv-tool">question · </span>
					<span className={entry.outcome ? "sv-target" : "sv-perm-wait"}>
						{first?.header ?? first?.question}
						{more > 0 ? ` +${more} more` : ""} · {entry.outcome ?? "waiting for you"}
					</span>
					{entry.question.agentType ? (
						<span className="sv-dim"> · {entry.question.agentType}</span>
					) : null}
				</Plain>
			);
		}
		case "formDeclined":
			return (
				<Plain cls="k-mode" entry={entry} glyph="·">
					{formDeclinedText(entry.message)}
				</Plain>
			);
		case "turn":
			return <TurnSep e={entry} />;
		case "unknown":
			return (
				<Toggle
					cls="k-other"
					entry={entry}
					glyph="·"
					right="not rendered"
					body={<ResultPreview label="raw" body={JSON.stringify(entry.raw, null, 2)} />}
				>
					<span className="sv-tool">unknown update </span>
					<span className="sv-target sv-mono">{entry.tag}</span>
				</Toggle>
			);
		case "optionDropped":
			return <OptionDroppedRow e={entry} />;
		case "replayDivider":
			return (
				<Divider
					text={
						replayedTurns > 0
							? `replayed from session · ${replayedTurns} earlier ${replayedTurns === 1 ? "turn" : "turns"}`
							: "replayed from session"
					}
				/>
			);
		case "historyTurn":
			return (
				<div className="sv-turnsep sv-histturn">
					<span className="sv-ts-line" />
				</div>
			);
		case "interrupted":
			return (
				<div className="sv-turnsep cancelled">
					<span className="sv-ts-line" />
					<span className="sv-ts-text">cancelled</span>
					<span className="sv-ts-line" />
				</div>
			);
		case "historyDivider":
			return (
				<Divider
					text={
						entry.truncated
							? "earlier conversation · older messages are not shown"
							: "earlier conversation"
					}
				/>
			);
		case "truncated":
			return (
				<div className="sv-row sv-truncated">
					<span className="sv-time" />
					<span className="sv-glyph">·</span>
					<span className="sv-gist sv-dim">
						earlier history not loaded · this view starts mid-conversation · the terminal shows all
						of it
					</span>
					<span className="sv-right" />
				</div>
			);
	}
};

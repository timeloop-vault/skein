// One tool call: Live Context's family row, an expand-in-place body, and, for
// a call with children (a sub-agent), the grouping rail under it.

import { type KeyboardEvent, type MouseEvent, useContext, useState } from "react";
import { ToolFamilyRow } from "../liveContext/toolRows.tsx";
import { stoppedByUser } from "./claudeRows.ts";
import { bodyParts, GROUP_ELIDE_OVER, groupWindow, hasBody, isGroupOpen } from "./layout.ts";
import { ToolBody } from "./ToolBody.tsx";
import { TranscriptContext } from "./TranscriptContext.ts";
import { TranscriptEntryView } from "./TranscriptEntryView.tsx";
import { toolName, toolRowInput } from "./toolPayload.ts";
import { childrenOf } from "./transcript.ts";
import "./toolcalls.css";

/** A click on a control inside the row (a preview's expand link) is not a toggle. */
const onControl = (e: MouseEvent | KeyboardEvent): boolean =>
	e.target instanceof Element && e.target !== e.currentTarget && !!e.target.closest("button, a");

export const ToolCallView = ({ toolCallId, atMs }: { toolCallId: string; atMs?: number }) => {
	const { state } = useContext(TranscriptContext);
	const [bodyOpen, setBodyOpen] = useState(false);
	const [groupOverride, setGroupOverride] = useState<boolean | null>(null);
	const [showAll, setShowAll] = useState(false);
	const call = state.toolCalls[toolCallId];
	if (!call) return null;

	const kids = childrenOf(state, toolCallId);
	const grouped = kids.length > 0;
	// TodoWrite/TaskCreate/TaskUpdate come out as plan_change without a plan_item,
	// which Live Context's rows would show blank: render them as a plain tool row.
	const input = toolRowInput(call);
	const kind = input.kind === "plan_change" ? "tool_call" : input.kind;
	const parts = bodyParts(call, toolName(call));
	const expandable = grouped || hasBody(parts);
	const groupOpen = grouped && isGroupOpen(groupOverride, call.status);
	const open = grouped ? groupOpen : bodyOpen;
	const toggle = () => {
		if (grouped) setGroupOverride(!groupOpen);
		else setBodyOpen(!bodyOpen);
	};
	const win = groupWindow(kids, showAll);
	const last = kids.filter((k) => k.type === "tool").at(-1);
	const lastCall = last?.type === "tool" ? state.toolCalls[last.toolCallId] : undefined;
	const stopped = stoppedByUser(call);
	const lastStopped = lastCall ? stoppedByUser(lastCall) : null;

	return (
		<div className={`sv-call sv-s-${call.status}`}>
			<div
				className={`sv-callrow${expandable ? " clickable" : ""}${call.status === "in_progress" ? " running" : ""}`}
				{...(expandable ? { role: "button", tabIndex: 0, "aria-expanded": open } : {})}
				onClick={expandable ? (e) => !onControl(e) && toggle() : undefined}
				onKeyDown={
					expandable
						? (e) => {
								if ((e.key === "Enter" || e.key === " ") && !onControl(e)) {
									e.preventDefault();
									toggle();
								}
							}
						: undefined
				}
			>
				{expandable ? <span className="sv-callchev">{open ? "▾" : "▸"}</span> : null}
				<ToolFamilyRow
					kind={kind}
					payload={input.payload}
					harness="claude"
					timestampMs={atMs ?? 0}
				/>
			</div>
			{stopped ? <div className="sv-gsum sv-stopped">{stopped}</div> : null}
			{grouped && !groupOpen && lastCall ? (
				<div className="sv-gsum">
					last: <span className="sv-gsum-t">{lastCall.title || toolName(lastCall)}</span>
					{lastStopped ? (
						<span className="sv-stopped"> · {lastStopped}</span>
					) : lastCall.status === "failed" ? (
						<span className="sv-err-text"> · failed</span>
					) : null}
				</div>
			) : null}
			{grouped && groupOpen ? (
				<div className="sv-children">
					{win.head.map((k) => (
						<TranscriptEntryView key={k.key} entry={k} nested />
					))}
					{win.hidden > 0 ? (
						<button type="button" className="sv-more" onClick={() => setShowAll(true)}>
							{win.hidden} more
						</button>
					) : null}
					{win.tail.map((k) => (
						<TranscriptEntryView key={k.key} entry={k} nested />
					))}
					{showAll && kids.length > GROUP_ELIDE_OVER ? (
						<button type="button" className="sv-more" onClick={() => setShowAll(false)}>
							show fewer
						</button>
					) : null}
				</div>
			) : null}
			{!grouped && bodyOpen ? <ToolBody parts={parts} /> : null}
		</div>
	);
};

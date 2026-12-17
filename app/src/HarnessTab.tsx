import { type MouseEvent as ReactMouseEvent, useState } from "react";
import { ContextChip } from "./ContextMarks.tsx";
import type { VersionNotice } from "./claudeVersion.ts";
import { badgeAriaLabel, badgeTitle, updateSegmentText } from "./claudeVersionText.ts";
import { CONTEXT_SIZE_KINDS } from "./contextSize.ts";
import { parseRoomKey } from "./daemonKeys.ts";
import type { DragProps } from "./dragProps.ts";
import { HChip, StatusDot } from "./HChip.tsx";
import { type AgentLabel, opencodeVersionLabel } from "./harnessAgent.ts";
import { requestDeliverNow } from "./mailDeliverNow.ts";
import { useMailHold } from "./mailHold.ts";
import { useUnreadMail } from "./mailStore.ts";
import { TabNameInput } from "./TabNameInput.tsx";
import { useTodoMenu } from "./todos/TodoMenuProvider.tsx";
import type { Harness } from "./types.ts";
import "./RoomStrip.css";
import "./HarnessColumn.css";
import "./tabDrag.css";
import "./HarnessTab.css";

export const HarnessTab = ({
	h,
	agent,
	active,
	closable,
	onClick,
	onClose,
	onRename,
	dragging,
	dropSide,
	dragKind,
	dragId,
	dragRoomId,
	onPointerDown,
	onPointerMove,
	onPointerUp,
	onPointerCancel,
	onLostPointerCapture,
	suppressClick,
	update,
}: {
	h: Harness;
	/** #248: surfaced in the hover popover, not on the tab — the tab is
	 *  already dense. */
	agent?: AgentLabel | null;
	active: boolean;
	closable: boolean;
	onClick: () => void;
	onClose: () => void;
	/** Inline rename on a double-click of the name; commits `Harness.name`. */
	onRename: (name: string) => void;
	/** #491: a newer Claude Code is installed than this harness runs.
	 *  Absent when there is no notice or the kind's mode is off. */
	update?: { notice: VersionNotice; refusal: string | null; onRestart: () => void } | undefined;
} & DragProps) => {
	// #329: the mailbox unread marker — read live so a message arriving
	// (or being read) updates the tab without a re-render trigger from
	// anywhere else.
	const mail = useUnreadMail(h.key);
	const hold = useMailHold(h.key);
	const openTodoMenu = useTodoMenu();
	// Local, unlike the room tab's (#241): nothing outside the tab opens it.
	const [renaming, setRenaming] = useState(false);
	return (
		<div
			// #335: right-click → add this harness (and its room) as a todo.
			// `dragRoomId` is the owning room's key, set by HarnessColumn.
			onContextMenu={(e) => {
				// Leave the native menu in the inline rename field (cut/copy/paste).
				if (renaming) return;
				const room = dragRoomId ? parseRoomKey(dragRoomId) : null;
				if (room) openTodoMenu(e, room, h.key);
			}}
			className={`sk-harness-tab ${active ? "active" : ""} ${dragging ? "dragging" : ""} ${dropSide ? `drop-${dropSide}` : ""}`}
			data-htab={h.id}
			onClick={() => {
				// #271: see RoomTab's onClick — same swallow-the-post-drop-click.
				if (suppressClick?.()) return;
				onClick();
			}}
			onDoubleClick={(e: ReactMouseEvent<HTMLDivElement>) => {
				// On the tab root and hit-tested, for the reason RoomTab's own
				// dblclick handler gives: the #271 drag's pointer capture
				// retargets the dblclick to this div, so a handler on the
				// name span itself never fires.
				if (renaming) return;
				const hit = document.elementFromPoint(e.clientX, e.clientY);
				const nameEl = hit instanceof Element ? hit.closest(".ht-name") : null;
				if (!nameEl || !e.currentTarget.contains(nameEl)) return;
				setRenaming(true);
			}}
			data-drag-kind={dragKind}
			data-drag-id={dragId}
			data-drag-room={dragRoomId}
			onPointerDown={onPointerDown}
			onPointerMove={onPointerMove}
			onPointerUp={onPointerUp}
			onPointerCancel={onPointerCancel}
			onLostPointerCapture={onLostPointerCapture}
		>
			<StatusDot status={h.status} />
			<HChip
				kind={h.kind}
				harnessId={h.id}
				harnessKey={h.key}
				agent={agent}
				version={opencodeVersionLabel(h)}
				mailCount={mail.count}
				mailFromRoomNames={mail.fromRoomNames}
				versionUpdate={
					update
						? { text: updateSegmentText(update.notice, update.refusal), refusal: update.refusal }
						: undefined
				}
			/>
			{renaming ? (
				<TabNameInput
					className="ht-name-input"
					initial={h.name}
					onCommit={(name) => {
						onRename(name);
						setRenaming(false);
					}}
					onCancel={() => setRenaming(false)}
				/>
			) : (
				<span className="ht-name">{h.name}</span>
			)}
			{/* #329: no `title` here — the hover popover (statusPopover.ts)
			 *  shows the same mail info as a segment, matching every other
			 *  hover on this tab instead of a native tooltip. */}
			{mail.count > 0 && hold.held && (
				// #413: mail held by the composer-draft guard — click delivers now.
				<span
					className="tab-mail tab-mail--held"
					title={
						hold.releaseRefusal
							? `Deliver now refused — ${hold.releaseRefusal}`
							: "Mail held — the prompt may hold a draft. Click to deliver now."
					}
					onClick={(e) => {
						e.stopPropagation();
						void requestDeliverNow(h.key);
					}}
				>
					✉ {mail.count} held
				</span>
			)}
			{mail.count > 0 && !hold.held && <span className="tab-mail">✉ {mail.count}</span>}
			{CONTEXT_SIZE_KINDS.has(h.kind) && <ContextChip harness={h} />}
			{update && (
				// #491: a real button so it is keyboard-reachable; the click
				// restarts in place (#490) and must not also switch tabs.
				<button
					type="button"
					className="tab-update"
					title={badgeTitle(update.notice, update.refusal)}
					aria-label={badgeAriaLabel(update.notice)}
					onPointerDown={(e) => e.stopPropagation()}
					onClick={(e) => {
						e.stopPropagation();
						update.onRestart();
					}}
				>
					↑
				</button>
			)}
			{/* Hidden mid-rename, as on the room tab: a stray click there
			    would close the harness the input is about to name. */}
			{closable && !renaming && (
				<span
					className="ht-x"
					onClick={(e) => {
						e.stopPropagation();
						onClose();
					}}
				>
					×
				</span>
			)}
		</div>
	);
};

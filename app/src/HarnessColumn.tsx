import { memo, type PointerEvent as ReactPointerEvent, useEffect, useRef } from "react";
import { useWorkingBackgroundTaskCount } from "./backgroundTasks.ts";
import { HarnessPicker } from "./components.tsx";
import type { DeviceChangeHandler, EntryChangeHandler } from "./DesignHarnessBody.tsx";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import type { DockedDesign } from "./designDock.ts";
import { HarnessActionsMenu } from "./HarnessActionsMenu.tsx";
import { HarnessPaneBody } from "./HarnessPaneBody.tsx";
import { harnessDisplayStatus, useHarnessActivity } from "./harnessActivity.ts";
import { agentLabel, opencodeVersionLabel, useObservedAgent } from "./harnessAgent.ts";
import type { GateResult } from "./harnessInputGate.ts";
import { modelLabel, modelText } from "./harnessModel.ts";
import { LiveHarnessTab } from "./LiveHarnessTab.tsx";
import type { ShellClaimSink } from "./opencodeShellClaim.ts";
import type { ShellStartResult } from "./postExitShell.ts";
import { type DefaultAgents, type VersionNoticeModes, versionNoticeModeFor } from "./prefs.ts";
import type { RemoteInput } from "./remoteCmd.ts";
import { appendReported } from "./reportedStatus/model.ts";
import { useReportedFor } from "./reportedStatus/useReportedStatus.ts";
import { useWorkingSubagentCount } from "./subagents.ts";
import { shownActiveId } from "./tempView.ts";
import type { Harness, HarnessKind, Room } from "./types.ts";
import { useHarnessModel } from "./useHarnessContextSizes.ts";
import "./StatusBar.css";
import "./HarnessColumn.css";

// ── Live wrappers that subscribe to the activity store ─────────────
//
// HarnessTab, RoomTab, and the status bar all need to reflect what
// each harness/room is *actually* doing right now (running / idle
// / exited) rather than the hard-coded "running" stamped at
// creation time. Each instance subscribes via the activity hooks;
// they only re-render on real phase changes so a harness streaming
// output continuously doesn't churn its tab. Epic #50 (foundation
// for #29, #12, etc.).

// L4/L5a — per-room aggregate status + derived badge now live in
// RoomStrip.tsx (#76): `LiveRoomTab` for one room, `GroupTab` for a
// repo group's top-level tab, which folds over all its rooms' harnesses.

export const LiveStatusBarChip = ({ harness, room }: { harness: Harness; room: Room }) => {
	const activity = useHarnessActivity(harness.key);
	// #277: reactively needed so "delegating · N agents" updates live
	// as subagents start/finish, not just on the next unrelated
	// harnessActivity emit.
	const workingCount = useWorkingSubagentCount(harness.key);
	// #447: background tasks join the same label.
	const taskCount = useWorkingBackgroundTaskCount(harness.key);
	// Dot color uses effectiveStatus so a waiting-but-acknowledged
	// harness renders grey (no pulse) in the bottom bar. The TEXT
	// keeps the underlying phase via activityToStatus — telling the
	// user "idle" when Claude is sitting at a prompt would be a lie;
	// the visual collapse to grey is a UX choice, the text isn't.
	// #86: "permission needed" (+ tool) rather than the bare word.
	// #277: "delegating · N agents" in place of bare "running" while
	// subagents are working. #421: no activity reads idle / "not
	// started", never the persisted status.
	const { status: dotStatus, label } = harnessDisplayStatus(
		HARNESS_KINDS[harness.kind].capabilities.pty,
		activity,
		harness.pendingNotifications ?? 0,
		workingCount,
		taskCount,
	);
	// #913: the room's reported status, appended to the text only. The dot
	// and its class stay the live phase; a report is never a verified fact.
	const report = useReportedFor(room, harness.key);
	return (
		<span className="seg">
			<span className={`dot-tiny st-${dotStatus}`} />
			{appendReported(label, report?.state ?? null)}
		</span>
	);
};

// #248: which agent the active harness is on, worded by `agentLabel` so
// an opencode harness says "started as" rather than claiming to know.
export const AgentStatusBarSeg = ({ harness }: { harness: Harness }) => {
	const label = agentLabel(harness, useObservedAgent(harness.key));
	const version = opencodeVersionLabel(harness); // #675
	const model = modelLabel(useHarnessModel(harness.key)); // #342
	if (!label && !version && !model) return null;
	return (
		<span className="seg sk-statusbar-agent" title={label?.title}>
			{label && <span className="pk">{label.key}</span>}
			{label?.value}
			{model && (
				<>
					{label && " · "}
					<span title={model.title}>{modelText(model)}</span>
				</>
			)}
			{version && (
				<>
					{(label || model) && " · "}
					{version}
				</>
			)}
		</span>
	);
};

// ── Harness column (per room) ──────────────────────────────────────
// Every room's column stays mounted at once; the App-level renderer
// toggles visibility with display:none. PTYs survive tab switches
// because LiveTerminal's effect is keyed on mountKey only.

export interface HarnessDrag {
	draggedHarnessId: string | null;
	dropTargetHarnessId: string | null;
	dropSide: "before" | "after" | null;
	// #271: pointer-based drag start, scoped to this room by the caller
	// (App.tsx curries roomId in); the rest — move/up/cancel — doesn't
	// need per-tab identity, so it's a single shared handler set.
	onPointerDown: (e: ReactPointerEvent<HTMLDivElement>, room: RoomKey, harnessId: string) => void;
	onPointerMove: (e: ReactPointerEvent<HTMLDivElement>) => void;
	onPointerUp: (e: ReactPointerEvent<HTMLDivElement>) => void;
	onPointerCancel: (e: ReactPointerEvent<HTMLDivElement>) => void;
	onLostPointerCapture: (e: ReactPointerEvent<HTMLDivElement>) => void;
	suppressClick: () => boolean;
}

export interface HarnessColumnProps {
	room: Room;
	fontSize: number;
	copyOnSelect: boolean;
	showPicker: boolean;
	// True iff this column's room is the active room. Combined with
	// `showPicker` and per-harness activeness, it tells each
	// LiveTerminal whether it should hold keyboard focus. Issue #22.
	roomActive: boolean;
	// Drag-and-drop wiring for harness reorder. Pre-resolved against
	// this column's room — `draggedHarnessId` is non-null only when
	// the active drag belongs to *this* room (cross-room drags are
	// rejected upstream). Issue #26.
	harnessDrag: HarnessDrag;
	/** Settings' per-kind default agents (#248), for the picker. */
	defaultAgents: DefaultAgents;
	onPick: (kind: HarnessKind, agent?: string, remote?: RemoteInput, hermesProfile?: string) => void;
	onAddHarness: (room: RoomKey) => void;
	onCancelPick: () => void;
	onSwitchHarness: (room: RoomKey, harness: HarnessKey) => void;
	onCloseHarness: (room: RoomKey, harness: HarnessKey) => void;
	onRenameHarness: (room: RoomKey, harness: HarnessKey, name: string) => void;
	onHarnessShellRequest: (room: RoomKey, harness: HarnessKey) => Promise<ShellStartResult>;
	onDesignEntryChange: EntryChangeHandler;
	onDesignDeviceChange: DeviceChangeHandler;
	dockedDesign: DockedDesign;
	/** Dock or undock a design harness (#551); room scope bound by the caller. */
	onDesignDock: (harness: HarnessKey, docked: boolean) => void;
	/** Reveal a docked design harness in the right pane. */
	onDesignShow: (harness: HarnessKey) => void;
	// SSE-captured opencode session-id callback (per harness, room
	// scope already bound by App).
	onOpencodeSessionCaptured: (harness: HarnessKey, sessionId: string) => void;
	// #116: opencode followed its TUI onto a different root session
	// (per harness, room scope already bound by App).
	onOpencodeSessionFollowed: (harness: HarnessKey, sessionId: string) => void;
	// #517: persist / release an opencode followed from the post-exit shell.
	opencodeShellClaim: (harness: HarnessKey) => ShellClaimSink;
	// #410: "Reattach telemetry" — room scope already bound by App,
	// forwarded to `HarnessActionsMenu` for the room's active harness.
	onReattachTelemetry: (harness: HarnessKey) => void;
	// #490: room scope already bound by RoomWorkspace.
	onRestartHarness: (harness: HarnessKey) => Promise<GateResult>;
	/** #615: per-harness env profile override (undefined = follow global). */
	onEnvProfileChange: (harness: HarnessKey, name: string | undefined) => void;
	/** #491: per-kind update-notice mode (Settings). */
	versionNoticeModes: VersionNoticeModes;
}

const HarnessColumnImpl = ({
	room,
	fontSize,
	copyOnSelect,
	showPicker,
	roomActive,
	harnessDrag,
	defaultAgents,
	onPick,
	onAddHarness,
	onCancelPick,
	onSwitchHarness,
	onCloseHarness,
	onRenameHarness,
	onHarnessShellRequest,
	onDesignEntryChange,
	onDesignDeviceChange,
	dockedDesign,
	onDesignDock,
	onDesignShow,
	onOpencodeSessionCaptured,
	onOpencodeSessionFollowed,
	opencodeShellClaim,
	onReattachTelemetry,
	onRestartHarness,
	onEnvProfileChange,
	versionNoticeModes,
}: HarnessColumnProps) => {
	const activeHarness = room.harnesses.find((h) => h.id === room.activeHarnessId);
	const tablistRef = useRef<HTMLDivElement | null>(null);

	// The tab list scrolls; the active tab follows. scrollLeft only —
	// scrollIntoView would also scroll ancestors (design README).
	// offsetLeft is tablist-relative because .sk-harness-tablist is
	// position:relative (the tabs' offsetParent) — without that the
	// values are body-relative and the follow lands ~7px off.
	// Deps include the harness list + roomActive so closing a tab to
	// the left of the active one, or re-showing a hidden room (which
	// can reset the scrollport), re-follows.
	// biome-ignore lint/correctness/useExhaustiveDependencies: room.harnesses is a deliberate trigger — tab removals shift offsets without changing the active id
	useEffect(() => {
		if (!roomActive) return;
		const list = tablistRef.current;
		if (!list) return;
		const el = list.querySelector<HTMLElement>(`[data-htab="${CSS.escape(room.activeHarnessId)}"]`);
		if (!el) return;
		if (el.offsetLeft < list.scrollLeft) {
			list.scrollLeft = el.offsetLeft;
		} else if (el.offsetLeft + el.offsetWidth > list.scrollLeft + list.clientWidth) {
			list.scrollLeft = el.offsetLeft + el.offsetWidth - list.clientWidth;
		}
	}, [room.activeHarnessId, room.harnesses, roomActive]);

	return (
		<div className="sk-harness-col">
			{/* #271: data-drag-strip (+ data-drag-room) covers this whole
			    outer row — tablist, `+ harness`, and the meta text — so a
			    drop anywhere past the last tab resolves to an end-of-strip
			    gap. See the room strip's own data-drag-strip above. */}
			<div className="sk-harness-tabs" data-drag-strip="harness" data-drag-room={room.key}>
				{/* Scrollable list + PINNED add button: without the split, a
				    room with many harnesses pushed `+ harness` off-screen at
				    laptop width (design README — the pinning is load-bearing). */}
				<div className="sk-harness-tablist" ref={tablistRef}>
					{room.harnesses.map((h) => (
						<LiveHarnessTab
							key={h.id}
							h={h}
							versionMode={versionNoticeModeFor(versionNoticeModes, h.kind)}
							onVersionRestart={onRestartHarness}
							active={shownActiveId(room.activeHarnessId, showPicker) === h.id}
							closable={room.harnesses.length > 1}
							onClick={() => onSwitchHarness(room.key, h.key)}
							onClose={() => onCloseHarness(room.key, h.key)}
							onRename={(name) => onRenameHarness(room.key, h.key, name)}
							dragging={harnessDrag.draggedHarnessId === h.id}
							dropSide={harnessDrag.dropTargetHarnessId === h.id ? harnessDrag.dropSide : null}
							dragKind="harness"
							dragId={h.id}
							dragRoomId={room.key}
							onPointerDown={(e) => harnessDrag.onPointerDown(e, room.key, h.id)}
							onPointerMove={harnessDrag.onPointerMove}
							onPointerUp={harnessDrag.onPointerUp}
							onPointerCancel={harnessDrag.onPointerCancel}
							onLostPointerCapture={harnessDrag.onLostPointerCapture}
							suppressClick={harnessDrag.suppressClick}
						/>
					))}
				</div>
				{/* #561: reads as the active tab while the picker owns the area. */}
				<div
					className={showPicker ? "sk-harness-add picking" : "sk-harness-add"}
					role="button"
					tabIndex={0}
					onKeyDown={(e) => {
						if (e.key === "Enter" || e.key === " ") {
							e.preventDefault();
							onAddHarness(room.key);
						}
					}}
					aria-pressed={showPicker}
					onClick={() => onAddHarness(room.key)}
				>
					+ harness
				</div>
				<HarnessActionsMenu
					activeHarness={activeHarness}
					versionMode={
						activeHarness ? versionNoticeModeFor(versionNoticeModes, activeHarness.kind) : "off"
					}
					cwd={room.cwd}
					onReattachTelemetry={onReattachTelemetry}
					onEnvProfileChange={onEnvProfileChange}
					onRestart={onRestartHarness}
				/>
				<div className="sk-harness-meta">
					<span>{room.branch ? `${room.repo} · ${room.branch}` : (room.cwd ?? "")}</span>
				</div>
			</div>

			{/*
			 * Mount every harness in this room at once; hide the
			 * inactive ones via display:none so xterm scrollback,
			 * cursor position, and PTY state survive harness-tab
			 * switches inside the room.
			 *
			 * Issue #25: when the picker is up we *also* hide every
			 * harness pane rather than unmounting them — unmounting
			 * fires LiveTerminal's cleanup, which detaches the view and
			 * drops the live Claude conversation's screen state we're trying
			 * to add a sibling to. The picker takes the flex space
			 * while present; harness panes survive untouched.
			 */}
			{showPicker && (
				<HarnessPicker
					cwd={room.cwd ?? ""}
					daemon={room.daemon}
					defaultAgents={defaultAgents}
					active={roomActive}
					onPick={onPick}
					onCancel={onCancelPick}
				/>
			)}
			{room.harnesses.map((h) => {
				// "Visible" = user can see and interact with this body:
				// room is active, no picker shadowing it, and this is the
				// room's active harness. Drives the focus effect in
				// LiveTerminal (#22).
				const visible = roomActive && !showPicker && h.id === room.activeHarnessId;
				return (
					<div
						key={h.id}
						style={{
							display: visible ? "flex" : "none",
							flexDirection: "column",
							flex: 1,
							minHeight: 0,
							// Pair with `.sk-harness-col`'s overflow:hidden — stops
							// xterm's canvas from pushing this wrapper taller when
							// the terminal font grows (#16).
							overflow: "hidden",
						}}
					>
						<HarnessPaneBody
							room={room}
							harness={h}
							visible={visible}
							fontSize={fontSize}
							copyOnSelect={copyOnSelect}
							docked={dockedDesign[h.key] === true}
							onShellRequest={() => onHarnessShellRequest(room.key, h.key)}
							onSessionCaptured={(sid) => onOpencodeSessionCaptured(h.key, sid)}
							onSessionFollowed={(sid) => onOpencodeSessionFollowed(h.key, sid)}
							opencodeClaim={opencodeShellClaim(h.key)}
							onEntryChange={onDesignEntryChange}
							onDeviceChange={onDesignDeviceChange}
							onDesignDock={onDesignDock}
							onDesignShow={onDesignShow}
						/>
					</div>
				);
			})}
		</div>
	);
};

// #594: memo'd so a state change in another room skips this one.
export const HarnessColumn = memo(HarnessColumnImpl);

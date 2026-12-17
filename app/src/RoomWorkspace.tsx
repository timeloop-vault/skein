import { useLayoutEffect, useMemo, useRef } from "react";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { publishDesignFocus } from "./designFocus.ts";
import { LeftSlot, RightSlot, type RoomHandlers } from "./RoomWorkspaceSlots.tsx";
import type { ActiveRoomKey } from "./roomKeys.ts";
import { Splitter } from "./Splitter.tsx";
import type { Room } from "./types.ts";
import type { useAppSettings } from "./useAppSettings.ts";
import type { useHarnessActions } from "./useHarnessActions.ts";
import type { useHarnessCreation } from "./useHarnessCreation.ts";
import type { useRoomsStore } from "./useRoomsStore.ts";
import type { useTabDrag } from "./useTabDrag.ts";
import "./RoomWorkspace.css";

type Store = ReturnType<typeof useRoomsStore>;
type Settings = ReturnType<typeof useAppSettings>;
type Actions = ReturnType<typeof useHarnessActions>;
type Creation = ReturnType<typeof useHarnessCreation>;
type TabDrag = Omit<ReturnType<typeof useTabDrag>, "refused">;

export interface RoomWorkspaceProps {
	activeRooms: Room[];
	activeRoomId: ActiveRoomKey;
	store: Store;
	actions: Actions;
	creation: Creation;
	settings: Settings;
	defaultShell: string[];
	showPicker: RoomKey | null;
	setShowPicker: (key: RoomKey | null) => void;
	drag: TabDrag;
	onReattachTelemetry: (room: RoomKey, harness: HarnessKey) => void;
	onEnvProfileChange: (room: RoomKey, harness: HarnessKey, name: string | undefined) => void;
}

// #594: one handler bag, stable for the component's life. Hooks upstream
// return fresh closures every render, so each handler reads the latest props
// through a ref and takes the roomId explicitly.
const useRoomHandlers = (p: RoomWorkspaceProps): RoomHandlers => {
	// Handlers read props via a ref updated in useLayoutEffect: call them only from events or
	// passive effects, never from a child's layout effect in the same commit.
	const latest = useRef(p);
	useLayoutEffect(() => {
		latest.current = p;
	});
	return useMemo(
		(): RoomHandlers => ({
			pick: (kind, agent, remote, hermesProfile) =>
				latest.current.creation.pickHarness(kind, agent, remote, hermesProfile),
			addHarness: (room) => latest.current.actions.addHarness(room),
			cancelPick: () => latest.current.setShowPicker(null),
			switchHarness: (room, harness) => latest.current.actions.selectHarness(room, harness),
			closeHarness: (room, harness) => latest.current.actions.closeHarness(room, harness),
			renameHarness: (room, harness, name) =>
				latest.current.actions.renameHarness(room, harness, name),
			shellRequest: (room, harness, argv) => latest.current.actions.startShell(room, harness, argv),
			designEntry: (room, harness, entry) =>
				latest.current.actions.setHarnessDesignEntry(room, harness, entry),
			designDevice: (room, harness, device) =>
				latest.current.actions.setHarnessDesignDevice(room, harness, device),
			designDock: (room, harness, docked) => {
				const { settings, actions } = latest.current;
				settings.setDesignDocked(harness, docked);
				// #551: reveal a docked design harness in its room's right pane.
				if (docked) settings.showDockedDesign(room, harness);
				else actions.switchHarnessInRoom(room, harness);
			},
			designShow: (room, harness) => latest.current.settings.showDockedDesign(room, harness),
			designPick: (room, harness) => latest.current.settings.setDesignPick(room, harness),
			designUndock: (room, harness) => {
				latest.current.settings.setDesignDocked(harness, false);
				latest.current.actions.switchHarnessInRoom(room, harness);
			},
			sessionCaptured: (room, harness, sid) =>
				latest.current.creation.writeBacks.setHarnessSessionId(room, harness, sid),
			sessionFollowed: (room, harness, sid) =>
				latest.current.creation.writeBacks.replaceHarnessSessionId(room, harness, sid),
			shellClaimSet: (room, harness, sid, port) =>
				latest.current.creation.writeBacks.setHarnessShellClaim(room, harness, sid, port),
			shellClaimRelease: (room, harness) =>
				latest.current.creation.writeBacks.clearHarnessShellClaim(room, harness),
			reattach: (room, harness) => latest.current.onReattachTelemetry(room, harness),
			envProfile: (room, harness, name) => latest.current.onEnvProfileChange(room, harness, name),
			restart: (room, harness) => latest.current.actions.restartHarness(room, harness),
			recreateWorktree: (room) => latest.current.store.recreateMissingWorktree(room),
			pickFolder: (room, newCwd) => latest.current.store.pickMissingFolder(room, newCwd),
			closeRoom: (room) => latest.current.store.closeRoom(room),
			retire: (room) => latest.current.store.retireMismatchedRoom(room),
			sameRepo: (room) => latest.current.store.confirmSameRepo(room),
			toggleTurnCosts: () => latest.current.settings.handleToggleTurnCosts(),
			branchChange: (room, branch) => latest.current.settings.handleBranchChange(room, branch),
			tabChange: (room, tab) => latest.current.settings.setRightPaneTab(room, tab),
			showInDesign: (room, pick, entry, threadId) => {
				const { settings, actions } = latest.current;
				const harness = pick.harnessId;
				if (pick.setEntry) actions.setHarnessDesignEntry(room, harness, entry);
				if (settings.dockedDesign[harness]) settings.showDockedDesign(room, harness);
				else actions.switchHarnessInRoom(room, harness);
				publishDesignFocus({ roomId: room, harnessId: harness, entry, threadId });
			},
			dragStart: (e, room, harnessId) =>
				latest.current.drag.startDrag(e, { kind: "harness", roomId: room, id: harnessId }),
			dragMove: (e) => latest.current.drag.dragHandlers.onPointerMove(e),
			dragUp: (e) => latest.current.drag.dragHandlers.onPointerUp(e),
			dragCancel: (e) => latest.current.drag.dragHandlers.onPointerCancel(e),
			dragLost: (e) => latest.current.drag.dragHandlers.onLostPointerCapture(e),
			suppressClick: () => latest.current.drag.suppressClick(),
		}),
		[],
	);
};

// The two-pane workspace: every active room's harness column on the left
// and its right pane on the right, all kept mounted and hidden with
// display:none so PTYs survive room switches.
export const RoomWorkspace = (p: RoomWorkspaceProps) => {
	const { drag, dropTarget } = p.drag;
	const s = p.settings;
	const h = useRoomHandlers(p);
	return (
		<Splitter
			className="sk-workspace"
			direction="row"
			size={s.harnessColWidth}
			defaultSize={640}
			onResize={s.setHarnessColWidth}
			minFirst={320}
			minSecond={320}
			first={p.activeRooms.map((r) => {
				const dragHere = drag?.kind === "harness" && drag.roomId === r.key ? drag : null;
				const dropHere =
					dropTarget?.kind === "harness" && dropTarget.roomId === r.key ? dropTarget : null;
				return (
					<div
						key={r.key}
						style={{
							display: r.key === p.activeRoomId ? "flex" : "none",
							flexDirection: "column",
							flex: 1,
							minHeight: 0,
						}}
					>
						<LeftSlot
							room={r}
							active={r.key === p.activeRoomId}
							missing={p.store.missingFolders.has(r.key)}
							mismatched={p.store.mismatchedRooms.has(r.key)}
							showPicker={p.showPicker === r.key}
							fontSize={s.fontSize}
							copyOnSelect={s.copyOnSelect}
							defaultShell={p.defaultShell}
							defaultAgents={s.defaultAgents}
							dockedDesign={s.dockedDesign}
							versionNoticeModes={s.versionNoticeModes}
							draggedHarnessId={dragHere ? dragHere.id : null}
							dropTargetHarnessId={dropHere ? dropHere.id : null}
							dropSide={dropHere ? dropHere.side : null}
							h={h}
						/>
					</div>
				);
			})}
			second={p.activeRooms.map((r) => (
				<div
					key={r.key}
					className="sk-right"
					style={{
						display: r.key === p.activeRoomId ? "flex" : "none",
					}}
				>
					{/* The right pane is two tabs (#212): Live Context — the
					    Plan / Activity card stack sourced from harness_actions
					    (issue #80) — and Review, the branch-vs-base diff and
					    comment surface that replaced the Diff card. Live
					    Context also keeps the status-bar branch fresh via a
					    lightweight git watcher (issue #18), the role LiveStatus
					    used to own. */}
					<RightSlot
						room={r}
						active={r.key === p.activeRoomId}
						gated={p.store.missingFolders.has(r.key) || p.store.mismatchedRooms.has(r.key)}
						showTurnCosts={s.showTurnCosts}
						tab={s.rightPaneTabs[r.key] ?? "context"}
						dockedDesign={s.dockedDesign}
						designPick={s.designPicks[r.key]}
						h={h}
					/>
				</div>
			))}
		/>
	);
};

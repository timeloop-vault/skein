import { memo, type PointerEvent as ReactPointerEvent, useCallback, useMemo } from "react";
import { type HarnessKey, harnessKey, type RoomKey } from "./daemonKeys.ts";
import type { DesignDevice } from "./designDevice.ts";
import { type DockedDesign, dockedDesignHarnesses } from "./designDock.ts";
import { HarnessColumn } from "./HarnessColumn.tsx";
import type { GateResult } from "./harnessInputGate.ts";
import { HostCardView } from "./hosts/HostCardView.tsx";
import { useHostUi } from "./hosts/HostUiContext.tsx";
import { hostCardOf, roomSlots } from "./hosts/hostDimming.ts";
import { MissingFolderCard } from "./MissingFolderCard.tsx";
import { PaneErrorBoundary } from "./PaneErrorBoundary.tsx";
import type { DefaultAgents, VersionNoticeModes } from "./prefs.ts";
import { RepoMismatchCard } from "./RepoMismatchCard.tsx";
import { RightPane, type RightPaneTab } from "./RightPane.tsx";
import type { Room } from "./types.ts";
import type { useHarnessCreation } from "./useHarnessCreation.ts";
import type { useRoomsStore } from "./useRoomsStore.ts";

type Store = ReturnType<typeof useRoomsStore>;
type Creation = ReturnType<typeof useHarnessCreation>;
type PointerEv = ReactPointerEvent<HTMLDivElement>;

// #594: one stable bag of handlers for every room's slots. Each takes the
// roomId explicitly and delegates through RoomWorkspace's latest-props ref, so
// its identity never changes and an unrelated state change in one room does not
// re-render the other rooms' columns and panes.
export interface RoomHandlers {
	pick: Creation["pickHarness"];
	addHarness: (room: RoomKey) => void;
	cancelPick: () => void;
	switchHarness: (room: RoomKey, harness: HarnessKey) => void;
	closeHarness: (room: RoomKey, harness: HarnessKey) => void;
	renameHarness: (room: RoomKey, harness: HarnessKey, name: string) => void;
	shellRequest: (room: RoomKey, harness: HarnessKey, argv: string[]) => void;
	designEntry: (room: RoomKey, harness: HarnessKey, entry: string) => void;
	designDevice: (room: RoomKey, harness: HarnessKey, device: DesignDevice | undefined) => void;
	designDock: (room: RoomKey, harness: HarnessKey, docked: boolean) => void;
	designShow: (room: RoomKey, harness: HarnessKey) => void;
	designPick: (room: RoomKey, harness: HarnessKey) => void;
	designUndock: (room: RoomKey, harness: HarnessKey) => void;
	sessionCaptured: (room: RoomKey, harness: HarnessKey, sessionId: string) => void;
	sessionFollowed: (room: RoomKey, harness: HarnessKey, sessionId: string) => void;
	shellClaimSet: (room: RoomKey, harness: HarnessKey, sessionId: string, port?: number) => void;
	shellClaimRelease: (room: RoomKey, harness: HarnessKey) => void;
	reattach: (room: RoomKey, harness: HarnessKey) => void;
	envProfile: (room: RoomKey, harness: HarnessKey, name: string | undefined) => void;
	restart: (room: RoomKey, harness: HarnessKey) => Promise<GateResult>;
	recreateWorktree: Store["recreateMissingWorktree"];
	pickFolder: Store["pickMissingFolder"];
	closeRoom: Store["closeRoom"];
	retire: Store["retireMismatchedRoom"];
	sameRepo: Store["confirmSameRepo"];
	toggleTurnCosts: () => void;
	branchChange: (room: RoomKey, branch: string | null) => void;
	tabChange: (room: RoomKey, tab: RightPaneTab) => void;
	showInDesign: (
		room: RoomKey,
		pick: { harnessId: HarnessKey; setEntry: boolean },
		entry: string,
		threadId: string,
	) => void;
	dragStart: (e: PointerEv, room: RoomKey, harnessId: string) => void;
	dragMove: (e: PointerEv) => void;
	dragUp: (e: PointerEv) => void;
	dragCancel: (e: PointerEv) => void;
	dragLost: (e: PointerEv) => void;
	suppressClick: () => boolean;
}

export interface LeftSlotProps {
	room: Room;
	active: boolean;
	missing: boolean;
	mismatched: boolean;
	showPicker: boolean;
	fontSize: number;
	copyOnSelect: boolean;
	defaultShell: string[];
	defaultAgents: DefaultAgents;
	dockedDesign: DockedDesign;
	versionNoticeModes: VersionNoticeModes;
	draggedHarnessId: string | null;
	dropTargetHarnessId: string | null;
	dropSide: "before" | "after" | null;
	h: RoomHandlers;
}

// The left slot of one room: the recovery card or the harness column.
export const LeftSlot = memo((p: LeftSlotProps) => {
	const { room, h } = p;
	const key = room.key;
	const daemon = room.daemon;
	const harnessDrag = useMemo(
		() => ({
			draggedHarnessId: p.draggedHarnessId,
			dropTargetHarnessId: p.dropTargetHarnessId,
			dropSide: p.dropSide,
			onPointerDown: h.dragStart,
			onPointerMove: h.dragMove,
			onPointerUp: h.dragUp,
			onPointerCancel: h.dragCancel,
			onLostPointerCapture: h.dragLost,
			suppressClick: h.suppressClick,
		}),
		[p.draggedHarnessId, p.dropTargetHarnessId, p.dropSide, h],
	);
	const onDesignDock = useCallback(
		(harnessId: string, docked: boolean) =>
			h.designDock(key, harnessKey(daemon, harnessId), docked),
		[h, key, daemon],
	);
	const onDesignShow = useCallback(
		(harnessId: string) => h.designShow(key, harnessKey(daemon, harnessId)),
		[h, key, daemon],
	);
	const onOpencodeSessionCaptured = useCallback(
		(harnessId: string, sid: string) => h.sessionCaptured(key, harnessKey(daemon, harnessId), sid),
		[h, key, daemon],
	);
	const onOpencodeSessionFollowed = useCallback(
		(harnessId: string, sid: string) => h.sessionFollowed(key, harnessKey(daemon, harnessId), sid),
		[h, key, daemon],
	);
	const opencodeShellClaim = useCallback(
		(harnessId: string) => ({
			set: (sid: string, port?: number) =>
				h.shellClaimSet(key, harnessKey(daemon, harnessId), sid, port),
			release: () => h.shellClaimRelease(key, harnessKey(daemon, harnessId)),
		}),
		[h, key, daemon],
	);
	const onReattachTelemetry = useCallback(
		(harnessId: string) => h.reattach(key, harnessKey(daemon, harnessId)),
		[h, key, daemon],
	);
	const onRestartHarness = useCallback(
		(harnessId: string) => h.restart(key, harnessKey(daemon, harnessId)),
		[h, key, daemon],
	);
	const onEnvProfileChange = useCallback(
		(harnessId: string, name: string | undefined) =>
			h.envProfile(key, harnessKey(daemon, harnessId), name),
		[h, key, daemon],
	);

	const hostUi = useHostUi();
	const hostCard = hostCardOf(room, hostUi.presenceOf);
	if (roomSlots(hostCard).left === "hostCard" && hostCard !== null) {
		// #989: a stub room of a host that is not connected has no folder to
		// judge, so this comes before the folder and repo cards.
		return (
			<HostCardView
				card={hostCard}
				hostName={hostUi.hostName(daemon)}
				daemonId={daemon}
				onOpenHosts={hostUi.openHosts}
			/>
		);
	}
	if (p.missing) {
		// #164: no HarnessColumn mounts here, so no LiveTerminal
		// spawns anywhere — a missing folder never silently runs
		// its harnesses somewhere else.
		return (
			<MissingFolderCard
				room={room}
				onRecreateWorktree={() => h.recreateWorktree(room)}
				onPickFolder={(newCwd) => void h.pickFolder(room, newCwd)}
				onClose={() => void h.closeRoom(key)}
			/>
		);
	}
	if (p.mismatched) {
		// #418: same gate — a different repository now lives here,
		// so nothing resumes until the user decides.
		return (
			<RepoMismatchCard
				room={room}
				onRetire={() => h.retire(key)}
				onRepoint={(newCwd) => void h.pickFolder(room, newCwd)}
				onSameRepo={() => void h.sameRepo(key)}
			/>
		);
	}
	return (
		<PaneErrorBoundary label="Harness column" resetKey={key}>
			<HarnessColumn
				room={room}
				fontSize={p.fontSize}
				copyOnSelect={p.copyOnSelect}
				defaultShell={p.defaultShell}
				showPicker={p.showPicker}
				roomActive={p.active}
				harnessDrag={harnessDrag}
				defaultAgents={p.defaultAgents}
				onPick={h.pick}
				onAddHarness={h.addHarness}
				onCancelPick={h.cancelPick}
				onSwitchHarness={h.switchHarness}
				onCloseHarness={h.closeHarness}
				onRenameHarness={h.renameHarness}
				onHarnessShellRequest={h.shellRequest}
				onDesignEntryChange={h.designEntry}
				onDesignDeviceChange={h.designDevice}
				dockedDesign={p.dockedDesign}
				onDesignDock={onDesignDock}
				onDesignShow={onDesignShow}
				onOpencodeSessionCaptured={onOpencodeSessionCaptured}
				onOpencodeSessionFollowed={onOpencodeSessionFollowed}
				opencodeShellClaim={opencodeShellClaim}
				onReattachTelemetry={onReattachTelemetry}
				versionNoticeModes={p.versionNoticeModes}
				onRestartHarness={onRestartHarness}
				onEnvProfileChange={onEnvProfileChange}
			/>
		</PaneErrorBoundary>
	);
});

export interface RightSlotProps {
	room: Room;
	active: boolean;
	gated: boolean;
	showTurnCosts: boolean;
	tab: RightPaneTab;
	dockedDesign: DockedDesign;
	designPick: HarnessKey | undefined;
	h: RoomHandlers;
}

// The right slot of one room: its RightPane (Live Context / Review / Design).
export const RightSlot = memo((p: RightSlotProps) => {
	const { room: r, h } = p;
	const key = r.key;
	const activeHarness = useMemo(
		() => r.harnesses.find((x) => x.id === r.activeHarnessId),
		[r.harnesses, r.activeHarnessId],
	);
	const docked = useMemo(
		() => dockedDesignHarnesses(r.harnesses, p.dockedDesign),
		[r.harnesses, p.dockedDesign],
	);
	const onBranchChange = h.branchChange;
	const design = useMemo(
		() => ({
			room: r,
			docked,
			pick: p.designPick,
			onPick: (harness: HarnessKey) => h.designPick(key, harness),
			onEntryChange: h.designEntry,
			onDeviceChange: h.designDevice,
			onUndock: (harness: HarnessKey) => h.designUndock(key, harness),
		}),
		[r, docked, p.designPick, h, key],
	);
	const onTabChange = useCallback((tab: RightPaneTab) => h.tabChange(key, tab), [h, key]);
	const onShowInDesign = useCallback(
		(pick: { harnessId: HarnessKey; setEntry: boolean }, entry: string, threadId: string) =>
			h.showInDesign(key, pick, entry, threadId),
		[h, key],
	);
	const hostUi = useHostUi();
	// #989: nothing of Live Context or Review mounts for a room whose host
	// is not connected, so no scope, sign-off, backfill or git watcher runs.
	if (roomSlots(hostCardOf(r, hostUi.presenceOf)).right === "empty") {
		return <div className="sk-right-host-note">Host not connected</div>;
	}
	if (!r.cwd) return null;
	return (
		<PaneErrorBoundary label="Right pane" resetKey={key}>
			<RightPane
				room={key}
				cwd={r.cwd}
				harnesses={r.harnesses}
				activeHarness={activeHarness}
				visible={p.active}
				gated={p.gated}
				showTurnCosts={p.showTurnCosts}
				onToggleTurnCosts={h.toggleTurnCosts}
				onBranchChange={onBranchChange}
				design={design}
				tab={p.tab}
				onTabChange={onTabChange}
				onShowInDesign={onShowInDesign}
			/>
		</PaneErrorBoundary>
	);
});

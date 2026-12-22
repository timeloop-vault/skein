// Skein interactive prototype — single React tree.
//
// Mental model:
//   - Tabs along the top are rooms (repo + branch + task + cwd).
//   - Each room owns N harnesses (Claude Code, opencode, gh copilot,
//     or a built-in shell). All harnesses in a room share the same
//     worktree.
//   - The right pane belongs to the room, not the harness — so when
//     you switch agents inside the same room, the diff and status
//     stay put.

import { useRef } from "react";
import { EmptyState, Titlebar, type TitlebarProps } from "./AppChrome.tsx";
import { AppOverlays } from "./AppOverlays.tsx";
import { AppShell, BootBody } from "./AppShell.tsx";
import { activeRoomView } from "./activeRoomView.ts";
import { buildOverlayProps } from "./buildOverlayProps.ts";
import { buildSettingsProps } from "./buildSettingsProps.ts";
import type { PaletteItem } from "./CommandPalette.tsx";
import { ControlCenter } from "./controlCenter/ControlCenter.tsx";
import type { RoomKey } from "./daemonKeys.ts";
import { usePermissionHarnessIds } from "./harnessActivity.ts";
import { HostUiContext } from "./hosts/HostUiContext.tsx";
import { useHostUiProvider } from "./hosts/useHostUiProvider.ts";
import { buildPaletteItems } from "./paletteItems.ts";
import { RoomTabStrip } from "./RoomTabStrip.tsx";
import { RoomWorkspace } from "./RoomWorkspace.tsx";
import { activeHarnessKeyOf } from "./roomKeys.ts";
import { StatusBar } from "./StatusBar.tsx";
import { useSettingsOpen } from "./settings/useSettingsOpen.ts";
import { TodoMenuProvider } from "./todos/TodoMenuProvider.tsx";
import { useTodoWiring } from "./todos/useTodoWiring.ts";
import { useActiveRoomFolderCheck } from "./useActiveRoomFolderCheck.ts";
import { useAppBackgroundWiring } from "./useAppBackgroundWiring.ts";
import { useAppHarnessMenu } from "./useAppHarnessMenu.ts";
import { useAppSettings } from "./useAppSettings.ts";
import { useAppShortcuts } from "./useAppShortcuts.ts";
import { useAppUiState } from "./useAppUiState.ts";
import { useHarnessActions } from "./useHarnessActions.ts";
import { useHarnessCreation } from "./useHarnessCreation.ts";
import { useHarnessNotifications } from "./useHarnessNotifications.ts";
import { useOpenInDesign } from "./useOpenInDesign.ts";
import { useOpenInFiles } from "./useOpenInFiles.ts";
import { useRenameHarnessProfiles } from "./useRenameHarnessProfiles.ts";
import { useRoomStripNav } from "./useRoomStripNav.ts";
import { useRoomsStore } from "./useRoomsStore.ts";
import { useTabDrag } from "./useTabDrag.ts";

// ── App ────────────────────────────────────────────────────────────

export default function App() {
	// #19: app-wide settings/prefs state — see useAppSettings.ts.
	const settings = useAppSettings();
	const { theme, density, chromeFontPt } = settings;
	// #86: every harness currently blocked on a permission dialog,
	// across every room — the status-bar urgent slot ranks these above
	// a plain pending-notifications backlog.
	const permissionHarnessIds = usePermissionHarnessIds();
	// Overlay flags, rename target, boot defaults, window effects, spawn env.
	const {
		showPicker,
		setShowPicker,
		showPalette,
		setShowPalette,
		showSettings,
		setShowSettings,
		showReopen,
		setShowReopen,
		renaming,
		setRenaming,
		defaultShell,
		defaultCwd,
		popoverRoomsRef,
		lastUsedByGroupRef,
		spawnEnv,
		saveSpawnSettings,
	} = useAppUiState();

	// #19: room lifecycle + persistence state — see useRoomsStore.ts.
	const store = useRoomsStore(setRenaming, lastUsedByGroupRef);
	const {
		roomsRef,
		activeRoomId,
		setActiveRoomId,
		activeRoomIdRef,
		loaded,
		loadFailed,
		setLoadFailed,
		checkRoomFolder,
		hydrateRooms,
		activeRooms,
		archivedRooms,
		archivedRoomsRef,
		room,
		activeHarness,
		unarchiveRoom,
		unarchiveRoomRef,
		closeRoom,
		switchRoom,
	} = store;
	useRenameHarnessProfiles(roomsRef);

	// Keyboard nav (Mod+Tab, Mod+1..9) keys off active rooms only —
	// archived ones aren't rendered as tabs.
	const activeRoomsRef = useRef(activeRooms);
	activeRoomsRef.current = activeRooms;
	// #331: keep in sync for the status-popover breakdown.
	popoverRoomsRef.current = roomsRef.current;

	// #19: room-strip navigation (drag-reorder, segments, group "last
	// used" memory, tab click resolution) and New Room opening — see
	// useRoomStripNav.ts. `reorderRoom`/`reorderHarness` feed `useTabDrag`
	// below, and `setShowNewRoom` feeds `useHarnessCreation`.
	const nav = useRoomStripNav(
		activeRooms,
		archivedRoomsRef,
		roomsRef,
		activeRoomId,
		activeRoomIdRef,
		activeRoomsRef,
		switchRoom,
		unarchiveRoomRef,
		lastUsedByGroupRef,
		store.mismatchedRooms,
		store.hostPresenceOf,
	);
	const {
		reorderRoom,
		reorderHarness,
		stripSegments,
		activeSegment,
		onSelectSegment,
		setShowNewRoom,
		openNewRoom,
		openNewRoomAt,
		openGroupPlaceholder,
	} = nav;

	// #19: harness/room action helpers — see useHarnessActions.ts. Called
	// before useHarnessCreation, which needs `switchHarnessInRoom`.
	const actions = useHarnessActions(
		switchRoom,
		activeRoomId,
		activeRooms,
		setShowPicker,
		setRenaming,
		roomsRef,
		store.hostPresenceOf,
	);
	const {
		startRenameRoom,
		endRenameRoom,
		commitRenameRoom,
		switchHarnessInRoom,
		selectHarness,
		jumpToHarness,
		cycleAlertedRoom,
		cycleAlertedHarness,
		addHarness,
		restartHarness,
	} = actions;

	const reopenRoom = async (key: RoomKey) => {
		await unarchiveRoom(key);
		setShowReopen(false);
	};

	// #19: harness/room creation — see useHarnessCreation.ts.
	const creation = useHarnessCreation(
		roomsRef,
		setActiveRoomId,
		activeRoomIdRef,
		defaultCwd,
		showPicker,
		setShowPicker,
		setShowNewRoom,
		switchHarnessInRoom,
		store.hostPresenceOf,
	);
	const { createRoomForUser: createRoom, writeBacks: wb, ensureFilesHarness } = creation;
	useOpenInFiles(roomsRef, activeRoomIdRef, switchRoom, switchHarnessInRoom, ensureFilesHarness);
	useOpenInDesign(roomsRef, activeRoomIdRef, switchRoom, creation, settings, actions);

	// #19: the notification engine (badge/toast/OS notifications, permission
	// and session-start listeners, transition logging) — see
	// useHarnessNotifications.ts. `displayedHarness` is the (active room,
	// active harness) tuple its clear-pending-on-view effect watches.
	const displayedHarness = room ? activeHarnessKeyOf(room) : null;
	const { toasts, dismissToast, jumpToToast, pushToast } = useHarnessNotifications(
		roomsRef,
		activeRoomIdRef,
		activeRoomId,
		displayedHarness,
		settings.notifyBadge,
		settings.notifyToast,
		settings.notifyOs,
		wb.replaceHarnessSessionId,
		wb.setHarnessShellClaim,
		wb.clearHarnessShellClaim,
		jumpToHarness,
		switchRoom,
	);

	// #410 reattach, #490 restart, #615 env profiles — see useAppHarnessMenu.ts.
	const menu = useAppHarnessMenu(roomsRef, activeRoomId, restartHarness, pushToast);

	// Pointer-based drag-to-reorder (#271) — see tabDrag.ts's header.
	const { drag, dropTarget, startDrag, dragHandlers, suppressClick } = useTabDrag(
		reorderRoom,
		reorderHarness,
	);

	useActiveRoomFolderCheck(roomsRef, activeRoomId, checkRoomFolder);

	const { addTodo, cc } = useTodoWiring(store, pushToast, stripSegments, selectHarness);

	// #19: window-level keyboard shortcuts + the handler refs they (and
	// the palette) read — see useAppShortcuts.ts.
	const { toggleFilesRef, toggleReviewRef } = useAppShortcuts({
		store,
		nav,
		actions,
		creation,
		settings,
		activeRoomsRef,
		lastUsedByGroupRef,
		setShowPalette,
		setShowSettings,
		toggleControlCenterRef: cc.toggleRef,
		addTodo,
	});

	// Also registers the #559 OS-wide Control Center shortcut; `failed` = it could not.
	const failed = useAppBackgroundWiring({ store, nav, actions, settings, cc, pushToast });

	const settingsOpen = useSettingsOpen(setShowSettings);
	const hostUi = useHostUiProvider(store, settingsOpen.openSettingsPage);
	const titlebarProps: TitlebarProps = {
		activeRoomLabel: room ? room.name : null,
		onOpenSettings: () => setShowSettings(true),
	};

	const settingsProps = {
		...buildSettingsProps(
			settings,
			spawnEnv,
			saveSpawnSettings,
			room?.cwd ?? defaultCwd,
			() => setShowSettings(false),
			failed,
		),
		...settingsOpen.dialogProps,
	};

	// Phase 4 / #19: items the command palette offers (paletteItems.ts).
	// Still called as a plain function every render, not useMemo'd — see
	// that module's header for why.
	const paletteItems: PaletteItem[] = buildPaletteItems({
		activeRooms,
		archivedRooms,
		room,
		activeHarness,
		activeRoomId,
		theme,
		switchRoom,
		selectHarness,
		setTheme: settings.setTheme,
		setShowReopen,
		openNewRoom,
		toggleFilesRef,
		toggleReviewRef,
		toggleControlCenter: cc.toggle,
		addHarness,
		startRenameRoom,
		closeRoom,
		closeHarness: actions.closeHarness,
		cycleAlertedRoom,
		cycleAlertedHarness,
		openSettingsPage: settingsOpen.openSettingsPage,
		...menu,
	});

	const overlayProps = buildOverlayProps(nav, store, settings, {
		defaultCwd,
		createRoom,
		showPalette,
		paletteItems,
		setShowPalette,
		showSettings,
		settingsProps,
		showReopen,
		reopenRoom,
		setShowReopen,
		toasts,
		jumpToToast,
		dismissToast,
	});
	const dragWiring = { drag, dropTarget, startDrag, dragHandlers, suppressClick };

	// Pre-hydration: rooms haven't loaded yet, so `activeRooms` is
	// transiently [] — a quiet shell, never the EmptyState (#39). The
	// rooms state only ever comes from the load snapshot and the
	// rooms-changed events, and a failed load leaves `loaded` false.
	if (!loaded) {
		return (
			<AppShell theme={theme} density={density} chromeFontPt={chromeFontPt}>
				<BootBody
					titlebarProps={titlebarProps}
					loadFailed={loadFailed}
					onRetry={() => {
						setLoadFailed(null);
						hydrateRooms();
					}}
				/>
			</AppShell>
		);
	}

	// Empty state — no *active* rooms. Archived rooms still in the list
	// show via the reopen modal (linked from the empty state too).
	if (activeRooms.length === 0) {
		return (
			<AppShell theme={theme} density={density} chromeFontPt={chromeFontPt}>
				<Titlebar {...titlebarProps} />
				<EmptyState
					onNew={() => void openNewRoom()}
					archivedCount={archivedRooms.filter((r) => r.retired === undefined).length}
					onReopen={() => setShowReopen(true)}
				/>
				<AppOverlays {...overlayProps} />
			</AppShell>
		);
	}

	// A harness-less room shows only the shell (daemon banner, confirm dialog
	// host, #1051), except the stub of a host that is not connected (#989): it
	// has no harnesses by design.
	if (!room || activeRoomView(room, activeHarness, store.hostPresenceOf) === "blank") {
		return (
			<AppShell theme={theme} density={density} chromeFontPt={chromeFontPt}>
				{null}
			</AppShell>
		);
	}

	return (
		<AppShell theme={theme} density={density} chromeFontPt={chromeFontPt}>
			<HostUiContext.Provider value={hostUi}>
				<TodoMenuProvider addTodo={addTodo}>
					<Titlebar {...titlebarProps} />
					<RoomTabStrip
						stripSegments={stripSegments}
						activeSegment={activeSegment}
						activeRoomId={activeRoomId}
						onSelectSegment={onSelectSegment}
						closeRoom={closeRoom}
						openNewRoom={openNewRoom}
						openNewRoomAt={openNewRoomAt}
						openGroupPlaceholder={openGroupPlaceholder}
						switchRoom={switchRoom}
						dragWiring={dragWiring}
						renaming={renaming}
						onStartRename={startRenameRoom}
						onRename={commitRenameRoom}
						onRenameEnd={endRenameRoom}
						controlCenterOpen={cc.open}
						onToggleControlCenter={cc.toggle}
					/>
					<div className="cc-host" data-cc={cc.open ? "open" : "closed"}>
						<div className="cc-workspace-slot">
							<RoomWorkspace
								activeRooms={activeRooms}
								activeRoomId={activeRoomId}
								store={store}
								actions={actions}
								creation={creation}
								settings={settings}
								defaultShell={defaultShell}
								showPicker={showPicker}
								setShowPicker={setShowPicker}
								drag={dragWiring}
								onReattachTelemetry={menu.onReattachTelemetry}
								onEnvProfileChange={menu.onEnvProfileChange}
							/>
						</div>
						<ControlCenter {...cc.props} />
					</div>
					<StatusBar
						activeHarness={activeHarness}
						room={room}
						liveBranches={settings.liveBranches}
						notifyUrgent={settings.notifyUrgent}
						activeRooms={activeRooms}
						activeRoomId={activeRoomId}
						permissionHarnessIds={permissionHarnessIds}
						jumpToHarness={jumpToHarness}
						switchRoom={switchRoom}
						onSwitchEnvProfile={menu.onSwitchEnvProfile}
					/>
					<AppOverlays {...overlayProps} />
				</TodoMenuProvider>
			</HostUiContext.Provider>
		</AppShell>
	);
}

import { useEffect, useRef } from "react";
import { useGlobalControlCenterShortcut } from "./controlCenter/useGlobalShortcut.ts";
import { isOfflineRoom } from "./hosts/offlineRoom.ts";
import { usePeersChangedNotices } from "./hosts/usePeersChangedNotices.ts";
import { startPhaseMirror } from "./phaseMirror.ts";
import { startPlanUsageMirror } from "./planUsageMirror.ts";
import { versionNoticeModeFor } from "./prefs.ts";
import { useReportedDaemons } from "./reportedStatus/useReportedStatus.ts";
import { useAcceptNotices } from "./thisComputer/useAcceptNotices.ts";
import type { NewToast } from "./toastStack.ts";
import { useAgentRequests } from "./useAgentRequests.ts";
import { useAgentRoomCreated } from "./useAgentRoomCreated.ts";
import type { useAppSettings } from "./useAppSettings.ts";
import { useClaudeVersionWatch } from "./useClaudeVersionWatch.ts";
import { useDaemonDelivery } from "./useDaemonDelivery.ts";
import type { useHarnessActions } from "./useHarnessActions.ts";
import { useHarnessContextSizes } from "./useHarnessContextSizes.ts";
import { useMailDisplay } from "./useMailDisplay.ts";
import { useOpenRequests } from "./useOpenRequests.ts";
import { useOsNotificationClicks } from "./useOsNotificationClicks.ts";
import type { useRoomStripNav } from "./useRoomStripNav.ts";
import type { useRoomsStore } from "./useRoomsStore.ts";

type Store = ReturnType<typeof useRoomsStore>;

// The hooks that only listen — OS-notification clicks, folder-open
// requests, agent mail, the phase mirror and the agent API's frontend half.
// Nothing here renders; App passes in what they each need.
export function useAppBackgroundWiring(a: {
	store: Store;
	nav: ReturnType<typeof useRoomStripNav>;
	actions: ReturnType<typeof useHarnessActions>;
	settings: ReturnType<typeof useAppSettings>;
	cc: { openPopout: () => void };
	pushToast: (entry: NewToast) => void;
}) {
	const { store, nav, actions, settings } = a;
	const { roomsRef, activeRoomIdRef, unarchiveRoomRef, loaded, loadedRef } = store;
	// #19: OS-notification click handling — see useOsNotificationClicks.ts.
	// #986: both name rooms and harnesses by key, so they get the keyed handlers.
	const keyedSwitchRef = useRef(store.switchRoom);
	keyedSwitchRef.current = store.switchRoom;
	const keyedSelectRef = useRef(actions.selectHarness);
	keyedSelectRef.current = actions.selectHarness;
	useOsNotificationClicks(
		roomsRef,
		unarchiveRoomRef,
		keyedSwitchRef,
		keyedSelectRef,
		loaded,
		loadedRef,
	);

	// Epic #255: a folder opened from outside Skein (`skein .`, a
	// `skein://open` link, a second launch with a path); see useOpenRequests.ts.
	useOpenRequests(
		roomsRef,
		activeRoomIdRef,
		unarchiveRoomRef,
		nav.openNewRoom,
		nav.openNewRoomAt,
		loaded,
		loadedRef,
		{
			roomsRef,
			unarchiveRoomRef,
			switchRoomRef: keyedSwitchRef,
			selectHarnessRef: keyedSelectRef,
		},
		a.pushToast,
	);

	// #329/#733: agent-mail display — the unread marker and the held mirror.
	// The daemon delivers; `useDaemonDelivery` reports the client-only facts
	// it needs. Scoped to active rooms only.
	useMailDisplay(store.activeRooms);
	// #913; #989: never ask a host that is not connected (its rooms are stubs).
	useReportedDaemons(store.activeRooms.filter((r) => !isOfflineRoom(r, store.hostPresenceOf)));
	useDaemonDelivery();
	useHarnessContextSizes(store.activeRooms); // #368

	// #491: Claude Code update notice — installed-version probe + auto policy.
	useClaudeVersionWatch(
		roomsRef,
		actions.restartHarness,
		versionNoticeModeFor(settings.versionNoticeModes, "claude"),
	);

	// #732: the daemon owns the harness phase machine; this mirrors its stream.
	// Idempotent, so StrictMode's double mount is harmless.
	useEffect(() => {
		void startPhaseMirror();
		void startPlanUsageMirror(); // #900
	}, []);

	// The webview's half of #328's `skein://agent-request` round trip: the
	// design-pane requests only (the room and harness verbs run in the
	// daemon since #734).
	useAgentRequests(
		roomsRef,
		actions.setHarnessDesignEntry,
		actions.setHarnessDesignDevice,
		activeRoomIdRef,
		actions.switchHarnessInRoom,
		(harness) => settings.dockedDesign[harness] === true,
		(room, harness) => settings.showDockedDesign(room, harness),
		store.switchRoom,
	);

	// #734: the daemon creates the room for `create_room`; this shows the toast.
	useAgentRoomCreated(a.pushToast);
	usePeersChangedNotices(a.pushToast); // #1110
	useAcceptNotices(); // #1210

	// #559: OS-wide raise of the Control Center pop-out. App renders only in
	// the main window (main.tsx swaps in ControlCenterPopout for the pop-out),
	// so this can never register from the second webview.
	return useGlobalControlCenterShortcut(settings.globalCcShortcut, a.cc.openPopout);
}

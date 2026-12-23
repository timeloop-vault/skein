// The app's one pending-room store and which placeholder is on screen (#449).
// Lives in App, not in the New Room dialog: a pending job outlives the dialog
// that started it.

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { reportTitledNotice } from "../argvFailure.ts";
import type { CreateRoomOptions, CreationOutcome } from "../creationOutcome.ts";
import type { DaemonId, RoomKey } from "../daemonKeys.ts";
import { newId } from "../harnessCreation.ts";
import type { CreateRoomArgs } from "../NewRoomDialogTypes.ts";
import type { ActiveRoomKey } from "../roomKeys.ts";
import { pendingNoticeBody } from "./pendingCardText.ts";
import {
	createPendingRooms,
	type PendingJob,
	type PendingRoom,
	type PendingSettled,
} from "./pendingRooms.ts";
import * as view from "./pendingView.ts";

/** What the dialog hands over; the hook adds the create itself. */
export type PendingRequest = Omit<PendingJob, "commit" | "ids">;

export interface UsePendingRooms {
	/** The placeholder in the main area; `null` = the active room shows. */
	shown: PendingRoom | null;
	/** `""` while the placeholder covers the workspace. */
	screenRoomId: ActiveRoomKey;
	screenRoomIdRef: { readonly current: ActiveRoomKey };
	/** App writes it: the Control Center is wired after this hook. */
	controlCenterOpenRef: { current: boolean };
	/** The strip's pending tabs. */
	tabs: { rooms: readonly PendingRoom[]; shownId: string | null; view: (id: string) => void };
	start: (request: PendingRequest) => void;
	retry: (id: string) => void;
	/** Failed entries only. */
	dismiss: (id: string) => void;
	roomSwitched: () => void;
}

export function usePendingRooms({
	createRoom,
	store: { setActiveRoomId, roomSelectSeq, activeRoomId, activeRooms, roomsRef },
}: {
	createRoom: (args: CreateRoomArgs, opts: CreateRoomOptions) => Promise<CreationOutcome>;
	store: {
		setActiveRoomId: (key: RoomKey) => void;
		activeRoomId: ActiveRoomKey;
		activeRooms: readonly unknown[];
		roomsRef: { readonly current: readonly { daemon: DaemonId; cwd?: string }[] };
		/** Bumps on every user room selection, also of the active room (#560). */
		roomSelectSeq: number;
	};
}): UsePendingRooms {
	// A ref beside the state: a job settles outside React and must read what
	// is viewed now, not what was viewed when it started.
	const viewedRef = useRef<view.ViewedPending>(null);
	const [viewedPendingId, setViewedState] = useState<view.ViewedPending>(null);
	const setViewed = useCallback((next: view.ViewedPending) => {
		viewedRef.current = next;
		setViewedState(next);
	}, []);

	const controlCenterOpenRef = useRef(false);

	// The store and its jobs live as long as the app, so everything they call
	// back into goes through refs holding this render's functions.
	const createRoomRef = useRef(createRoom);
	createRoomRef.current = createRoom;
	const onSettledRef = useRef<(e: PendingSettled) => void>(() => {});
	onSettledRef.current = (e) => {
		const next = view.settled(viewedRef.current, e, controlCenterOpenRef.current);
		setViewed(next.viewed);
		if (e.outcome === "failed") {
			// The placeholder shows the reason; unseen, it must still be told.
			if (next.notify) reportTitledNotice(e.room.name, pendingNoticeBody(e.room), null);
			return;
		}
		const key = e.created?.roomKey;
		if (!key) return;
		if (next.activate) setActiveRoomId(key);
		else reportTitledNotice(e.room.name, pendingNoticeBody(e.room), key);
	};

	const [store] = useState(() =>
		createPendingRooms({
			newId: () => newId("p"),
			onSettled: (e) => onSettledRef.current(e),
			rooms: () => roomsRef.current,
		}),
	);
	const pending = useSyncExternalStore(store.subscribe, store.list);

	const start = useCallback(
		(job: PendingRequest) => {
			const id = store.start({
				...job,
				ids: { roomId: newId("s"), harnessId: newId("h") },
				commit: (args, ids, retry) => createRoomRef.current(args, { background: true, ids, retry }),
			});
			setViewed(view.started(id));
		},
		[store, setViewed],
	);
	const viewPending = useCallback((id: string) => setViewed(view.viewRequested(id)), [setViewed]);
	const dismiss = useCallback(
		(id: string) => {
			store.dismiss(id);
			// A running job cannot be dismissed and keeps its placeholder.
			if (store.list().some((r) => r.id === id)) return;
			setViewed(view.dismissed(viewedRef.current, id));
		},
		[store, setViewed],
	);
	const roomSwitched = useCallback(() => setViewed(view.roomSwitched()), [setViewed]);

	// Every user path to a real room goes through `switchRoom`, which bumps this.
	// biome-ignore lint/correctness/useExhaustiveDependencies: the bump is the trigger
	useEffect(() => roomSwitched(), [roomSelectSeq, roomSwitched]);

	const shown = view.shownPending(pending, viewedPendingId, activeRooms.length > 0);
	// A card standing in counts as viewed. Settling reads `viewed`, and the
	// job's own room arrives (ending the stand-in) before the job settles.
	const shownId = shown?.id ?? null;
	useEffect(() => {
		if (shownId !== null) setViewed(shownId);
	}, [shownId, setViewed]);
	const screenRoomId = view.onScreenRoom(activeRoomId, shown !== null);
	const screenRoomIdRef = useRef(screenRoomId);
	screenRoomIdRef.current = screenRoomId;

	return {
		shown,
		screenRoomId,
		screenRoomIdRef,
		controlCenterOpenRef,
		tabs: { rooms: pending, shownId, view: viewPending },
		start,
		retry: store.retry,
		dismiss,
		roomSwitched,
	};
}

// React wiring for roomsProjection.ts (#758 batch 5): the rooms-changed
// subscription, the hydrate handshake, and the exit-path flush. The state only
// ever changes from the snapshot and the event stream: this hook sends no room
// writes (those are room commands).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type Dispatch, type SetStateAction, useCallback, useEffect, useRef } from "react";
import type { DaemonId } from "./daemonKeys.ts";
import { registerRoomsFlusher } from "./roomsFlush.ts";
import {
	createRoomsProjection,
	type RoomsProjection,
	type RoomsUpdater,
} from "./roomsProjection.ts";
import { ROOMS_CHANGED_EVENT, type RoomsChanged } from "./roomsWire.ts";
import type { Room, WireRoom } from "./types.ts";

export interface RoomsProjectionDeps {
	setRooms: Dispatch<SetStateAction<Room[]>>;
}

export function useRoomsProjection(d: RoomsProjectionDeps) {
	const { setRooms } = d;

	const projRef = useRef<RoomsProjection | null>(null);
	if (projRef.current === null) projRef.current = createRoomsProjection();

	/** Buffer `daemon`'s events from here until its finishHydrate. */
	const beginHydrate = useCallback((daemon: DaemonId) => {
		projRef.current?.begin(daemon);
	}, []);

	/**
	 * The updater that installs `daemon`'s rows as loaded plus its buffered
	 * events applied; `seq` is the load's. Other daemons' rooms are untouched.
	 */
	const finishHydrate = useCallback(
		(daemon: DaemonId, rows: readonly WireRoom[], seq?: number): RoomsUpdater =>
			projRef.current?.finish(daemon, rows, seq) ?? ((prev) => [...prev]),
		[],
	);

	// Subscribed once at mount so an event emitted while `listen` is still
	// resolving is not lost; the projection buffers until the load finishes.
	// The projection is consulted outside any setRooms updater (StrictMode
	// runs updaters twice).
	useEffect(() => {
		let cancelled = false;
		let off: (() => void) | null = null;
		listen<RoomsChanged>(ROOMS_CHANGED_EVENT, (event) => {
			const update = projRef.current?.apply(event.payload);
			if (update) setRooms((prev) => update(prev));
		}).then(
			(fn) => {
				if (cancelled) fn();
				else off = fn;
			},
			(e) => console.error("rooms-changed listen failed", e),
		);
		return () => {
			cancelled = true;
			off?.();
		};
	}, [setRooms]);

	// The daemon debounces non-structural writes (#594); ask it to write them
	// out. Best-effort: the page may be going away (reload, webview teardown).
	const flushRoomsSave = useCallback(async () => {
		try {
			await invoke<void>("rooms_flush");
		} catch (err) {
			console.error("[skein] rooms_flush failed:", err instanceof Error ? err.message : err);
		}
	}, []);

	useEffect(() => {
		registerRoomsFlusher(flushRoomsSave);
		const onHide = () => {
			if (document.visibilityState === "hidden") void flushRoomsSave();
		};
		const onPageHide = () => void flushRoomsSave();
		document.addEventListener("visibilitychange", onHide);
		window.addEventListener("pagehide", onPageHide);
		return () => {
			registerRoomsFlusher(null);
			document.removeEventListener("visibilitychange", onHide);
			window.removeEventListener("pagehide", onPageHide);
		};
	}, [flushRoomsSave]);

	// The projection itself, for the remote hosts' rooms (#989), which load and
	// close their slots beside the local daemon's.
	return { beginHydrate, finishHydrate, flushRoomsSave, projection: projRef.current };
}

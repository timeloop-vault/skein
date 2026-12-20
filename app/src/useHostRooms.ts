// The rooms of the paired remote hosts in the rooms state (#989, D6): live
// rooms while a host is connected, its cached rooms (stubs, dimmed by the UI)
// while it is enabled but not connected, none while it is disabled or removed.
// The decisions are hosts/hostRooms.ts, their execution hosts/hostRoomsRunner.ts;
// this hook only wires the host list, the projection and the rooms state.
// Runs beside the local hydrate and shares nothing with its #167 failure state.

import { invoke } from "@tauri-apps/api/core";
import {
	type Dispatch,
	type SetStateAction,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
	useSyncExternalStore,
} from "react";
import { asDaemonId, type DaemonId } from "./daemonKeys.ts";
import { hostsStore } from "./hosts/appHostsStore.ts";
import { type HostPresence, hostPresence } from "./hosts/hostPresence.ts";
import { decideHostRooms } from "./hosts/hostRooms.ts";
import { createHostRoomsRunner, type HostRoomsRunner } from "./hosts/hostRoomsRunner.ts";
import { presenceWithLoad } from "./hosts/presenceWithLoad.ts";
import type { HostView } from "./hosts/types.ts";
import type { RoomsProjection } from "./roomsProjection.ts";
import type { DbLoadOutcome } from "./roomsStoreProbe.ts";
import type { Room } from "./types.ts";

export interface HostRoomsDeps {
	projection: Pick<RoomsProjection, "begin" | "finish" | "replace" | "setHostOrder">;
	setRooms: Dispatch<SetStateAction<Room[]>>;
	rooms: Room[];
}

export function useHostRooms({ projection, setRooms, rooms }: HostRoomsDeps) {
	const { hosts, known } = useSyncExternalStore(hostsStore.subscribe, hostsStore.getSnapshot);
	const hostsRef = useRef<HostView[]>(hosts);
	hostsRef.current = hosts;
	const prevRef = useRef<HostView[] | null>(null);

	// Bumped when a host's rooms become loaded (or stop being), so the presence
	// below is recomputed: a connected host is not `live` before its first load.
	const [loadedVersion, setLoadedVersion] = useState(0);

	const runnerRef = useRef<HostRoomsRunner | null>(null);
	if (runnerRef.current === null) {
		runnerRef.current = createHostRoomsRunner({
			projection,
			apply: (update) => setRooms((prev) => update(prev)),
			load: (daemon) => invoke<DbLoadOutcome>("db_load_rooms", { daemon }),
			storage: window.localStorage,
			isLive: (daemon) => {
				const h = hostsRef.current.find((x) => x.daemonId === daemon);
				return h !== undefined && hostPresence(h).kind === "live";
			},
			schedule: (fn, ms) => {
				const t = setTimeout(fn, ms);
				return () => clearTimeout(t);
			},
			onLoadedChange: () => setLoadedVersion((n) => n + 1),
		});
	}

	// Retries and in-flight loads end with the hook. Resetting `prevRef` makes a
	// dev-mode effect re-run decide afresh instead of finding nothing changed.
	useEffect(
		() => () => {
			runnerRef.current?.dispose();
			prevRef.current = null;
		},
		[],
	);

	useEffect(() => {
		// Before the first list the hosts say nothing, not even that there are none.
		if (!known) return;
		const prev = prevRef.current;
		prevRef.current = hosts;
		const ids: DaemonId[] = [];
		for (const h of hosts) {
			try {
				ids.push(asDaemonId(h.daemonId));
			} catch {
				// not an id rooms can be keyed by
			}
		}
		const order = projection.setHostOrder(ids);
		setRooms((cur) => order(cur));
		runnerRef.current?.run(decideHostRooms(prev, hosts));
	}, [known, hosts, projection, setRooms]);

	useEffect(() => {
		runnerRef.current?.onRooms(rooms);
	}, [rooms]);

	/** How a daemon's rooms are shown: null for the local daemon (and any id
	 *  that is not a paired host). */
	// biome-ignore lint/correctness/useExhaustiveDependencies: loadedVersion is the re-run trigger for the runner's loaded state, which is read through a ref.
	const hostPresenceOf = useCallback(
		(daemon: DaemonId): HostPresence | null => {
			const h = hosts.find((x) => x.daemonId === daemon);
			if (h === undefined) return null;
			// `live` only once this connection's rooms are loaded.
			return presenceWithLoad(h, runnerRef.current?.isLoaded(daemon) ?? false);
		},
		[hosts, loadedVersion],
	);

	return useMemo(() => ({ hosts, hostPresenceOf }), [hosts, hostPresenceOf]);
}

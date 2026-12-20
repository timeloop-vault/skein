// What the rooms state does about each remote host when the host list changes
// (#989, D6). Pure: no React, no Tauri. The runner (hostRoomsRunner.ts) carries
// the decisions out.
//
//   load    the host is connected and this is a new connection: load its rooms
//           (a reconnect carries a new `generation`, so it reloads: a new daemon
//           process restarts its event seq, which the old watermark would drop)
//   stub    enabled but not connected: its cached rooms, dimmed
//   drop    disabled: no rooms at all (the cache is kept for a later enable)
//   forget  gone from the list: no rooms, and the cache is removed

import { asDaemonId, type DaemonId } from "../daemonKeys.ts";
import { type HostPresence, hostPresence } from "./hostPresence.ts";
import type { HostView } from "./types.ts";

export interface HostRoomsAction {
	daemon: DaemonId;
	kind: "load" | "stub" | "drop" | "forget";
}

/** One connection of a host: changes on every reconnect, also to the same
 *  daemon process (the shell's generation) or a replaced one (instance id). */
function connectionOf(host: HostView): string | null {
	const s = host.state;
	return s !== null && s.state === "connected" ? `${s.instanceId}#${s.generation}` : null;
}

interface Seen {
	presence: HostPresence["kind"];
	connection: string | null;
}

function seen(host: HostView): Seen {
	return { presence: hostPresence(host).kind, connection: connectionOf(host) };
}

/**
 * `prev` is the list the last decisions were made for (null before the first
 * known list), `next` the list now. Nothing is returned for a host whose
 * relevant facts did not change, so a name change or a second card text never
 * reloads a thing.
 */
export function decideHostRooms(
	prev: readonly HostView[] | null,
	next: readonly HostView[],
): HostRoomsAction[] {
	const before = new Map<string, Seen>();
	for (const h of prev ?? []) before.set(h.daemonId, seen(h));
	const out: HostRoomsAction[] = [];
	const present = new Set<string>();
	for (const h of next) {
		present.add(h.daemonId);
		let daemon: DaemonId;
		try {
			daemon = asDaemonId(h.daemonId);
		} catch {
			continue; // not an id this client can key rooms by
		}
		const was = before.get(h.daemonId);
		const now = seen(h);
		switch (now.presence) {
			case "live":
				if (was === undefined || was.presence !== "live" || was.connection !== now.connection) {
					out.push({ daemon, kind: "load" });
				}
				break;
			case "dimmed":
				if (was === undefined || was.presence !== "dimmed") out.push({ daemon, kind: "stub" });
				break;
			case "hidden":
				// Nothing was shown for a host that was not known before.
				if (was !== undefined && was.presence !== "hidden") out.push({ daemon, kind: "drop" });
				break;
		}
	}
	for (const id of before.keys()) {
		if (present.has(id)) continue;
		try {
			out.push({ daemon: asDaemonId(id), kind: "forget" });
		} catch {
			// never keyed, so nothing to forget
		}
	}
	return out;
}

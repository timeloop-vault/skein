// Daemon-qualified keys (#986): two daemons can hold the same room and
// harness ids, so the frontend keys rooms and harnesses by (daemon id, id).
// There is no special "local" value: the local daemon is keyed by its own id.
//
// Pure: no React, no Tauri.

export type DaemonId = string & { readonly __brand: "DaemonId" };
export type RoomKey = string & { readonly __brand: "RoomKey" };
export type HarnessKey = string & { readonly __brand: "HarnessKey" };

const SEP = "/";

/** A bare wire id: a plain string, not one of the branded strings above, so a
 *  key cannot be wrapped a second time (#1060). */
export type BareId = string & { readonly __brand?: never };

/** A daemon id is a UUID; "/" is the key separator, so it cannot appear. */
export function asDaemonId(raw: string): DaemonId {
	if (raw === "" || raw.includes(SEP)) {
		throw new Error(`invalid daemon id: ${JSON.stringify(raw)}`);
	}
	return raw as DaemonId;
}

function join(daemon: DaemonId, id: string): string {
	if (id === "") {
		throw new Error("empty id in key");
	}
	// #1060: a key widened to `string` gets past the types.
	if (id.startsWith(`${daemon}${SEP}`)) {
		throw new Error(`id is already a key: ${JSON.stringify(id)}`);
	}
	return `${daemon}${SEP}${id}`;
}

function split(key: string): { daemon: DaemonId; id: string } {
	const at = key.indexOf(SEP);
	if (at <= 0 || at === key.length - 1) {
		throw new Error(`malformed key: ${JSON.stringify(key)}`);
	}
	return { daemon: key.slice(0, at) as DaemonId, id: key.slice(at + 1) };
}

export function roomKey(daemon: DaemonId, roomId: BareId): RoomKey {
	return join(daemon, roomId) as RoomKey;
}

export function harnessKey(daemon: DaemonId, harnessId: BareId): HarnessKey {
	return join(daemon, harnessId) as HarnessKey;
}

export function splitRoomKey(key: RoomKey): {
	daemon: DaemonId;
	roomId: string;
} {
	const { daemon, id } = split(key);
	return { daemon, roomId: id };
}

export function splitHarnessKey(key: HarnessKey): {
	daemon: DaemonId;
	harnessId: string;
} {
	const { daemon, id } = split(key);
	return { daemon, harnessId: id };
}

export function daemonOfRoom(key: RoomKey): DaemonId {
	return split(key).daemon;
}

export function daemonOfHarness(key: HarnessKey): DaemonId {
	return split(key).daemon;
}

function wellFormed(raw: string): boolean {
	const at = raw.indexOf(SEP);
	return at > 0 && at < raw.length - 1;
}

/** For values read back from storage: null unless `<daemon>/<id>`. */
export function parseRoomKey(raw: string): RoomKey | null {
	return wellFormed(raw) ? (raw as RoomKey) : null;
}

export function parseHarnessKey(raw: string): HarnessKey | null {
	return wellFormed(raw) ? (raw as HarnessKey) : null;
}

export function sameDaemon(a: RoomKey | HarnessKey, b: RoomKey | HarnessKey): boolean {
	return split(a).daemon === split(b).daemon;
}

/** The key of the harness an event payload names, from its top-level `daemon`
 *  and the bare id; null (with one warning) when the payload names no daemon,
 *  since it cannot then be told apart from another daemon's harness. */
export function harnessKeyOfEvent(
	event: string,
	daemon: unknown,
	harnessId: string,
): HarnessKey | null {
	if (typeof daemon !== "string" || daemon === "" || daemon.includes(SEP)) {
		console.warn(`[skein] ${event} without a daemon id dropped`);
		return null;
	}
	return harnessKey(daemon as DaemonId, harnessId);
}

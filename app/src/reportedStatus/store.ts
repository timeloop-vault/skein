// Webview store for the newest `status:` mail per room (#913). Fetches
// `mail_last_status_by_room` on first use and on every `skein://mail-changed`;
// getters are synchronous because the status popovers are plain DOM code.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { type DaemonId, type RoomKey, roomKey } from "../daemonKeys.ts";
import type { LastStatusRow } from "./model.ts";

type Row = Pick<LastStatusRow, "body" | "createdMs">;

// `mail_last_status_by_room` answers for ONE daemon (#986), so the rows are held
// per daemon and keyed by room key; the flat map is what readers see.
let byDaemon: ReadonlyMap<DaemonId, ReadonlyMap<RoomKey, Row>> = new Map();
let rows: ReadonlyMap<RoomKey, Row> = new Map();
// The daemons that hold rooms, set by the app (useReportedDaemons).
let daemons: readonly DaemonId[] = [];
let started = false;
const subscribers = new Set<() => void>();

function sameRows(a: ReadonlyMap<RoomKey, Row>, b: ReadonlyMap<RoomKey, Row>): boolean {
	if (a.size !== b.size) return false;
	for (const [key, r] of a) {
		const o = b.get(key);
		if (!o || o.body !== r.body || o.createdMs !== r.createdMs) return false;
	}
	return true;
}

async function fetchDaemon(
	daemon: DaemonId,
): Promise<[DaemonId, ReadonlyMap<RoomKey, Row> | null]> {
	try {
		const fetched = await invoke<LastStatusRow[]>("mail_last_status_by_room", { daemon });
		return [
			daemon,
			new Map(
				fetched.map((r) => [roomKey(daemon, r.roomId), { body: r.body, createdMs: r.createdMs }]),
			),
		];
	} catch (e) {
		console.warn("[skein] mail_last_status_by_room failed:", daemon, e);
		return [daemon, null];
	}
}

async function fetchOnce(): Promise<void> {
	const asked = daemons;
	const results = await Promise.all(asked.map(fetchDaemon));
	// A failed daemon keeps its previous rows; a daemon no longer asked is dropped.
	const nextBy = new Map<DaemonId, ReadonlyMap<RoomKey, Row>>();
	for (const [daemon, got] of results) {
		const kept = got ?? byDaemon.get(daemon);
		if (kept) nextBy.set(daemon, kept);
	}
	const next = new Map<RoomKey, Row>();
	for (const m of nextBy.values()) for (const [k, r] of m) next.set(k, r);
	byDaemon = nextBy;
	if (sameRows(rows, next)) return;
	rows = next;
	for (const fn of [...subscribers]) fn();
}

let inFlight: Promise<void> | null = null;
let dirty = false;

async function drain(): Promise<void> {
	try {
		do {
			dirty = false;
			await fetchOnce();
		} while (dirty);
	} finally {
		inFlight = null;
	}
}

/// Re-fetch, coalesced: one fetch in flight at a time. A call during a fetch
/// marks it dirty and shares the chain, so it resolves only after a fetch that
/// started after the call. A failure keeps the previous map.
function refresh(): Promise<void> {
	if (inFlight) {
		dirty = true;
		return inFlight;
	}
	inFlight = drain();
	return inFlight;
}

function start(): void {
	if (started) return;
	started = true;
	listen("skein://mail-changed", () => void refresh()).catch((e: unknown) => {
		console.warn("[skein] listen skein://mail-changed failed:", e);
	});
	void refresh();
}

export const reportedStatus = {
	get(room: RoomKey): Row | undefined {
		start();
		return rows.get(room);
	},
	getAll(): ReadonlyMap<RoomKey, Row> {
		start();
		return rows;
	},
	subscribe(fn: () => void): () => void {
		start();
		subscribers.add(fn);
		return () => {
			subscribers.delete(fn);
		};
	},
	/// The daemons to ask (those that hold rooms); a changed set refetches.
	setDaemons(next: readonly DaemonId[]): void {
		const sorted = [...new Set(next)].sort();
		if (sorted.length === daemons.length && sorted.every((d, i) => d === daemons[i])) return;
		daemons = sorted;
		if (started) void refresh();
	},
	refresh,
};

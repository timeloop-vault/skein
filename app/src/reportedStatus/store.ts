// Webview store for the newest `status:` mail per room (#913). Fetches
// `mail_last_status_by_room` on first use and on every `skein://mail-changed`;
// getters are synchronous because the status popovers are plain DOM code.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { LastStatusRow } from "./model.ts";

type Row = Pick<LastStatusRow, "body" | "createdMs">;

let rows: ReadonlyMap<string, Row> = new Map();
let started = false;
const subscribers = new Set<() => void>();

function sameRows(a: ReadonlyMap<string, Row>, b: ReadonlyMap<string, Row>): boolean {
	if (a.size !== b.size) return false;
	for (const [id, r] of a) {
		const o = b.get(id);
		if (!o || o.body !== r.body || o.createdMs !== r.createdMs) return false;
	}
	return true;
}

async function fetchOnce(): Promise<void> {
	let fetched: LastStatusRow[];
	try {
		fetched = await invoke<LastStatusRow[]>("mail_last_status_by_room");
	} catch (e) {
		console.warn("[skein] mail_last_status_by_room failed:", e);
		return;
	}
	const next = new Map(fetched.map((r) => [r.roomId, { body: r.body, createdMs: r.createdMs }]));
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
	get(roomId: string): Row | undefined {
		start();
		return rows.get(roomId);
	},
	getAll(): ReadonlyMap<string, Row> {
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
	refresh,
};

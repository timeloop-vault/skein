// Mail's display duties (#329, #413), the whole of what the webview does with
// mail since the daemon delivers it itself (#733): keep `mailStore.ts`'s
// per-harness unread marker fresh, and mirror the daemon's held-mail set into
// `mailHold.ts`. Called once from `useAppBackgroundWiring` with the current
// (non-archived) rooms; the tab marker lives in `HarnessTab` via
// `useUnreadMail` / `useMailHold`.
//
// The marker refreshes on `skein://mail-changed` (a message landed for the
// harness, or it read some) and once when a harness first appears. The held
// set is seeded from `mail_held_snapshot` and kept by `skein://mail-held`
// (`mailHeldMirror.ts` orders the two so neither loses an update).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import {
	type HarnessKey,
	harnessKey,
	harnessKeyOfEvent,
	type RoomKey,
	splitHarnessKey,
	splitRoomKey,
} from "./daemonKeys.ts";
import { logBoth } from "./frontendLog.ts";
import { mailHeldMirror } from "./mailHeldMirrorInstance.ts";
import { mailHold } from "./mailHold.ts";
import { type MailUnread, mailStore } from "./mailStore.ts";
import { resolveLocalDaemonId } from "./resolveLocalDaemonId.ts";
import type { Room } from "./types.ts";

export function useMailDisplay(rooms: readonly Room[]): void {
	const roomOfRef = useRef<Map<HarnessKey, RoomKey>>(new Map());
	const seededRef = useRef<Set<HarnessKey>>(new Set());

	const refreshMarker = (room: RoomKey, key: HarnessKey): void => {
		const { daemon, roomId } = splitRoomKey(room);
		const { harnessId } = splitHarnessKey(key);
		invoke<MailUnread>("mail_unread", { daemon, roomId, harnessId })
			.then((res) => {
				mailStore.set(key, res.count, res.fromRoomNames);
			})
			.catch((err: unknown) => {
				logBoth("warn", "skein::mail", `[skein] mail_unread failed for ${key}: ${String(err)}`);
			});
	};

	// biome-ignore lint/correctness/useExhaustiveDependencies: refreshMarker closes only over refs and module singletons.
	useEffect(() => {
		const roomOf = roomOfRef.current;
		const seen = new Set<HarnessKey>();
		for (const room of rooms) {
			for (const h of room.harnesses) {
				seen.add(h.key);
				roomOf.set(h.key, room.key);
			}
		}
		// Forget harnesses that are gone (closed, or the room archived).
		for (const id of [...roomOf.keys()]) {
			if (seen.has(id)) continue;
			roomOf.delete(id);
			seededRef.current.delete(id);
			mailStore.forget(id);
			mailHold.forget(id);
			mailHeldMirror.forget(id);
		}
		for (const id of seen) {
			if (seededRef.current.has(id)) continue;
			seededRef.current.add(id);
			const roomId = roomOf.get(id);
			if (roomId !== undefined) refreshMarker(roomId, id);
		}
	}, [rooms]);

	// biome-ignore lint/correctness/useExhaustiveDependencies: refreshMarker closes only over refs and module singletons.
	useEffect(() => {
		const unlistenPromise = listen<{ daemon?: string; roomId: string; harnessId: string }>(
			"skein://mail-changed",
			(event) => {
				const { daemon, harnessId } = event.payload;
				const key = harnessKeyOfEvent("mail-changed event", daemon, harnessId);
				if (key === null) return;
				const room = roomOfRef.current.get(key);
				if (room !== undefined) refreshMarker(room, key);
			},
		);
		return () => {
			void unlistenPromise.then((un) => un());
		};
	}, []);

	// Listen first, then ask for the snapshot: an event in between is buffered
	// by the mirror and replayed on top of it.
	useEffect(() => {
		let cancelled = false;
		const unlistenPromise = listen<{
			daemon?: string;
			harnessId: string;
			held: boolean;
			seq?: number;
		}>("skein://mail-held", (event) => {
			const { daemon, harnessId, held, seq } = event.payload;
			const key = harnessKeyOfEvent("mail-held event", daemon, harnessId);
			if (key === null) return;
			mailHeldMirror.event(seq === undefined ? { key, held } : { key, held, seq });
		});
		// The snapshot is the local daemon's: its seq is compared only with that
		// daemon's events (mailHeldMirror.ts).
		void unlistenPromise.then(() =>
			resolveLocalDaemonId()
				.then(async (daemon) => {
					const snap = await invoke<{ seq: number; harnessIds: string[] }>("mail_held_snapshot", {
						daemon,
					});
					if (!cancelled) {
						const keys = snap.harnessIds.map((id) => harnessKey(daemon, id));
						mailHeldMirror.snapshot(daemon, keys, snap.seq);
					}
				})
				.catch((err: unknown) => {
					logBoth("warn", "skein::mail", `[skein] mail_held_snapshot failed: ${String(err)}`);
				}),
		);
		return () => {
			cancelled = true;
			void unlistenPromise.then((un) => un());
		};
	}, []);
}

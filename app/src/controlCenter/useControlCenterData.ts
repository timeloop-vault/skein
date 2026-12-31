// Live data for the Control Center (#492): one RoomSnapshot per open
// room. The synchronous half (harness phase/label/times) is read from the
// in-memory stores on every render and re-rendered by their
// subscriptions; the async half (sign-off, last mail status line, branch)
// is fetched only while the view is visible.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useMemo, useReducer, useRef, useState } from "react";
import { backgroundTasks } from "../backgroundTasks.ts";
import { type HarnessKey, parseHarnessKey, type RoomKey } from "../daemonKeys.ts";
import { HARNESS_KINDS } from "../data.tsx";
import { harnessActivity } from "../harnessActivity.ts";
import { harnessDisplayStatus } from "../harnessActivityLabels.ts";
import type { HarnessActivity } from "../harnessActivityTypes.ts";
import { reportedStatus } from "../reportedStatus/store.ts";
import { useReportedStatuses } from "../reportedStatus/useReportedStatus.ts";
import { fetchSignoff, signoffRequired } from "../review/signoff.ts";
import { subagents } from "../subagents.ts";
import type { Harness, Room } from "../types.ts";
import {
	guardOffline,
	type HarnessSnapshot,
	isTurnStart,
	maxOrNull,
	type RoomSnapshot,
	type SignoffSnapshot,
} from "./model.ts";

const REFRESH_MS = 10_000;
export const CLOCK_MS = 30_000;
const SYNC_MS = 1_500;

function snapshotSignature(s: HarnessSnapshot): string {
	return `${s.key}:${s.status}:${s.display}:${s.label}:${s.lastActivityAt ?? ""}:${s.since ?? ""}`;
}

interface Remote {
	signoff: SignoffSnapshot | null;
	branch: string | null;
}

/// When something meaningful last happened. PTY output time is deliberately
/// not used: every PTY chunk bumps it, including cursor/prompt redraws and
/// the resize redraw when the workspace is shown or hidden. An agent (one
/// that has delivered a turn signal, `lastTurnSignal !== null`) has real
/// turn signals and phase changes; a shell or other PTY without one only has
/// a submitted line (its phase also flips idle -> running on a bare redraw,
/// so phaseSince lies) or its spawn/exit.
export function meaningfulActivityAt(activity: HarnessActivity | null | undefined): number | null {
	if (!activity) return null;
	const stamps: (number | null)[] = [activity.lastSubmitAt];
	if (activity.lastTurnSignal !== null) {
		stamps.push(activity.lastTurnSignal?.at ?? null, activity.phaseSince);
	} else {
		stamps.push(activity.spawnedAt, activity.phase === "exited" ? activity.phaseSince : null);
	}
	return maxOrNull(stamps);
}

function harnessSnapshot(h: Harness, turnStartedAt: number | null): HarnessSnapshot {
	const activity = harnessActivity.get(h.key);
	const pty = HARNESS_KINDS[h.kind].capabilities.pty;
	const { status: display, label } = harnessDisplayStatus(
		pty,
		activity,
		h.pendingNotifications ?? 0,
		subagents.workingCount(h.key),
		backgroundTasks.workingCount(h.key),
	);
	return {
		key: h.key,
		name: h.name,
		kind: h.kind,
		status: activity?.phase ?? "idle",
		display,
		label,
		lastActivityAt: meaningfulActivityAt(activity),
		since: activity?.phaseSince ?? null,
		turnStartedAt,
	};
}

async function fetchRoom(room: Room): Promise<Remote> {
	const cwd = room.cwd ?? "";
	const [signoff, branch] = await Promise.all([
		cwd
			? fetchSignoff(room.key, cwd).then(
					(s): SignoffSnapshot => ({
						approved: s.approved,
						stale: s.stale,
						unresolvedCount: s.unresolvedCount,
						unaddressedCount: s.unaddressedCount,
						required: signoffRequired(s),
					}),
					() => null,
				)
			: Promise.resolve(null),
		cwd
			? invoke<string | null>("git_head_branch", { daemon: room.daemon, path: cwd }).then(
					(b) => b,
					() => null,
				)
			: Promise.resolve(null),
	]);
	return { signoff, branch };
}

export function useControlCenterData(
	rooms: Room[],
	visible: boolean,
	// #989: rooms of a host that is not connected. No read is made for them.
	offline: ReadonlySet<RoomKey>,
): ReadonlyMap<RoomKey, RoomSnapshot> {
	const offlineRef = useRef(offline);
	offlineRef.current = offline;
	const offlineSig = [...offline].sort().join(",");
	const [version, bump] = useReducer((n: number) => n + 1, 0);
	const [remote, setRemote] = useState<ReadonlyMap<RoomKey, Remote>>(new Map());
	const statuses = useReportedStatuses();
	const [now, setNow] = useState(() => Date.now());
	const roomsRef = useRef(rooms);
	roomsRef.current = rooms;
	// Latest new-turn start per harness; recorded even while closed.
	const turnStarts = useRef(new Map<HarnessKey, number>());

	useEffect(
		() =>
			harnessActivity.subscribeTransitions((key, from, to) => {
				if (isTurnStart(from, to)) turnStarts.current.set(key, Date.now());
			}),
		[],
	);

	// Stable key so the subscriptions only re-attach when the harness set changes.
	const harnessKeysSig = rooms.flatMap((r) => r.harnesses.map((h) => h.key)).join(",");

	// Live stores -> re-render.
	useEffect(() => {
		if (!visible) return;
		bump();
		const unsubs = harnessKeysSig
			.split(",")
			.map(parseHarnessKey)
			.filter((id): id is HarnessKey => id !== null)
			.flatMap((id) => [
				harnessActivity.subscribe(id, bump),
				subagents.subscribe(id, bump),
				backgroundTasks.subscribe(id, bump),
			]);
		// Poll a cheap signature of what the rows show: `lastActivityAt` reads
		// `lastTurnSignal` and `lastSubmitAt`, which the activity store mutates
		// in place without emit (harnessActivityDeferral.ts, harnessActivityIo.ts).
		let lastSig = "";
		const poll = setInterval(() => {
			const sig = roomsRef.current
				.flatMap((r) => r.harnesses.map((h) => snapshotSignature(harnessSnapshot(h, null))))
				.join("|");
			if (sig !== lastSig) {
				lastSig = sig;
				bump();
			}
		}, SYNC_MS);
		return () => {
			for (const u of unsubs) u();
			clearInterval(poll);
		};
	}, [visible, harnessKeysSig]);

	// Relative-time clock.
	useEffect(() => {
		if (!visible) return;
		setNow(Date.now());
		const t = setInterval(() => setNow(Date.now()), CLOCK_MS);
		return () => clearInterval(t);
	}, [visible]);

	// Async parts.
	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef is read live; room keys re-run on set change
	useEffect(() => {
		if (!visible) return;
		let cancelled = false;
		let inFlight = false;
		let again = false;

		const run = async () => {
			if (cancelled) return;
			if (inFlight) {
				again = true;
				return;
			}
			inFlight = true;
			try {
				const current = roomsRef.current.filter((r) => !offlineRef.current.has(r.key));
				const [, results] = await Promise.all([
					reportedStatus.refresh(),
					Promise.all(
						current.map(async (r): Promise<[RoomKey, Remote | null]> => {
							try {
								return [r.key, await fetchRoom(r)];
							} catch (e) {
								console.warn(`[skein] control center fetch failed for ${r.key}:`, e);
								return [r.key, null];
							}
						}),
					),
				]);
				if (cancelled) return;
				setRemote((prev) => {
					const next = new Map<RoomKey, Remote>();
					for (const [id, res] of results) {
						const old = prev.get(id);
						if (res) next.set(id, res);
						else if (old) next.set(id, old);
					}
					return next;
				});
			} finally {
				inFlight = false;
				if (again && !cancelled) {
					again = false;
					void run();
				}
			}
		};

		void run();
		const timer = setInterval(() => void run(), REFRESH_MS);
		const unlistens = ["skein://review-changed", "skein://mail-changed"].map((ev) =>
			listen(ev, () => void run()),
		);
		return () => {
			cancelled = true;
			clearInterval(timer);
			for (const u of unlistens) {
				void u.then((off) => off());
			}
		};
	}, [visible, offlineSig, rooms.map((r) => `${r.key}@${r.cwd ?? ""}`).join("|")]);

	// biome-ignore lint/correctness/useExhaustiveDependencies: version/now are the re-read triggers for the external stores
	return useMemo(() => {
		const out = new Map<RoomKey, RoomSnapshot>();
		if (!visible) return out;
		for (const room of rooms) {
			const r = remote.get(room.key);
			const s = statuses.get(room.key);
			out.set(
				room.key,
				guardOffline(
					{
						roomKey: room.key,
						harnesses: room.harnesses.map((h) =>
							harnessSnapshot(h, turnStarts.current.get(h.key) ?? null),
						),
						signoff: r?.signoff ?? null,
						lastStatus: s ? { body: s.body, createdMs: s.createdMs } : null,
						branch: r?.branch ?? room.branch ?? null,
					},
					offline.has(room.key),
				),
			);
		}
		return out;
	}, [rooms, remote, statuses, version, now, visible, offline]);
}

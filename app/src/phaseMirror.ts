// The webview's mirror of the daemon's harness phase machine (#732 part 2).
//
// The authority is the daemon's Rust `PhaseService`; it publishes a
// `PhaseUpdate` on `skein://harness-phase` for every transition, for a #277
// delegation deferral arming (on change only, no periodic tick). `seq` is the
// per-daemon event seq shared with every event kind: it rises but is not
// contiguous per harness or per kind, and nothing here assumes it starts at 1.
// This module keeps the latest update per harness, notifies listeners in
// the order the old in-process machine did, and decides nothing itself.
//
// The core (`applyUpdate`, `applySnapshot` and the stores) imports nothing
// from Tauri's runtime, so it is testable with plain objects. `startPhaseMirror`
// is the thin boundary: listen, buffer, fetch the snapshot, reconcile.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { BackgroundTaskEntry } from "./backgroundTasks.ts";
import { type DaemonId, type HarnessKey, harnessKey } from "./daemonKeys.ts";
import { logToRust } from "./frontendLog.ts";
import type { ActivityPhase, HarnessActivity, TransitionSource } from "./harnessActivityTypes.ts";
import { resolveLocalDaemonId } from "./resolveLocalDaemonId.ts";
import type { SubagentEntry } from "./subagents.ts";

export const HARNESS_PHASE_EVENT = "skein://harness-phase";

/// One phase change the daemon reports in an update, oldest first (the wire
/// form: `harnessId` is the daemon's bare id; listeners get a `HarnessKey`).
export interface PhaseTransition {
	harnessId: string;
	from: ActivityPhase;
	to: ActivityPhase;
	source: TransitionSource;
	atMs: number;
	hasUserInput: boolean;
}

/// Mirror of `PhaseUpdate` in skein-daemon `harness_phase/stream.rs`.
export interface PhaseUpdate {
	/// Top-level on every event the app forwards (#985); absent on a snapshot
	/// reply, which `applySnapshot` tags. An untagged update is dropped.
	daemon?: string;
	seq: number;
	harnessId: string;
	roomId: string;
	/// `null`: the harness was forgotten.
	view: HarnessActivity | null;
	subagents: SubagentEntry[];
	backgroundTasks: BackgroundTaskEntry[];
	transitions: PhaseTransition[];
	delegationArmed: boolean;
}

type TransitionCb = (
	key: HarnessKey,
	from: ActivityPhase,
	to: ActivityPhase,
	source: TransitionSource,
) => void;

const records = new Map<HarnessKey, HarnessActivity>();
const subagentLists = new Map<HarnessKey, readonly SubagentEntry[]>();
const taskLists = new Map<HarnessKey, readonly BackgroundTaskEntry[]>();
/// Per key, so each daemon's seq counts on its own (seqs of two daemons are
/// unrelated numbers).
const lastSeq = new Map<HarnessKey, number>();
/// Harness key -> task ids a ceiling notice has already announced. Client
/// side bookkeeping only; the daemon never sets `overdueReported`.
const announcedOverdue = new Map<HarnessKey, Set<string>>();

const harnessListeners = new Map<HarnessKey, Set<() => void>>();
const subagentListeners = new Map<HarnessKey, Set<() => void>>();
const taskListeners = new Map<HarnessKey, Set<() => void>>();
const transitionListeners = new Set<TransitionCb>();
const deferralListeners = new Set<(key: HarnessKey) => void>();
const permissionListeners = new Set<() => void>();

const EMPTY_SUBAGENTS: readonly SubagentEntry[] = [];
const EMPTY_TASKS: readonly BackgroundTaskEntry[] = [];
let permissionIds: ReadonlySet<HarnessKey> = new Set();

function safely(fn: () => void): void {
	try {
		fn();
	} catch (e) {
		console.error("[skein] phase mirror listener threw", e);
	}
}

function fire(map: Map<HarnessKey, Set<() => void>>, key: HarnessKey): void {
	for (const cb of [...(map.get(key) ?? [])]) safely(cb);
}

function addTo<K, V>(map: Map<K, Set<V>>, key: K, cb: V): () => void {
	let set = map.get(key);
	if (!set) {
		set = new Set();
		map.set(key, set);
	}
	set.add(cb);
	return () => {
		const s = map.get(key);
		if (!s) return;
		s.delete(cb);
		if (s.size === 0) map.delete(key);
	};
}

const sameJson = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

function recomputePermissionIds(): void {
	const next = new Set<HarnessKey>();
	for (const [key, a] of records) if (a.phase === "permission") next.add(key);
	if (next.size === permissionIds.size && [...next].every((key) => permissionIds.has(key))) return;
	permissionIds = next;
	for (const cb of [...permissionListeners]) safely(cb);
}

/// The key an update belongs to, or null (with one warning) when the update
/// names no daemon: it cannot be told apart from another daemon's harness.
function keyOf(u: PhaseUpdate): HarnessKey | null {
	if (typeof u.daemon !== "string" || u.daemon === "") {
		console.warn("[skein] phase update without a daemon id dropped", u.harnessId);
		return null;
	}
	return harnessKey(u.daemon as DaemonId, u.harnessId);
}

function dispatchEvents(u: PhaseUpdate, key: HarnessKey): void {
	for (const t of u.transitions) {
		for (const cb of [...transitionListeners]) safely(() => cb(key, t.from, t.to, t.source));
	}
	if (u.delegationArmed) {
		for (const cb of [...deferralListeners]) safely(() => cb(key));
	}
}

/// Announce the transitions of an update whose state is already covered (a
/// buffered event the snapshot passed); touches no state.
function announceOnly(u: PhaseUpdate): void {
	const key = keyOf(u);
	if (key !== null) dispatchEvents(u, key);
}

/// Apply one update from the stream or a snapshot. Returns false when its
/// state was stale (`seq` not above the last applied for the harness).
export function applyUpdate(u: PhaseUpdate): boolean {
	const id = keyOf(u);
	if (id === null) return false;
	const seen = lastSeq.get(id);
	if (seen !== undefined && u.seq <= seen) {
		// Built before a snapshot that already holds its state, but delivered
		// after it (or buffered at start-up). The record and lists stay as the
		// snapshot left them, yet its transitions were never announced: the
		// snapshot carries none. The protocol is one ordered stream with no
		// redelivery, so each transition arrives here at most once and this
		// cannot fire twice.
		dispatchEvents(u, id);
		return false;
	}
	lastSeq.set(id, u.seq);

	const prev = records.get(id);
	let changed = false;
	if (u.view === null) {
		changed = records.delete(id);
		announcedOverdue.delete(id);
	} else {
		// #912: an older daemon sends no `question`; read it as false.
		const next: HarnessActivity = { ...u.view, question: u.view.question ?? false };
		if (!prev || !sameJson(prev, next)) {
			records.set(id, next);
			changed = true;
		}
	}

	const prevSubs = subagentLists.get(id) ?? EMPTY_SUBAGENTS;
	const subsChanged = !sameJson(prevSubs, u.subagents);
	if (subsChanged) {
		if (u.subagents.length === 0 || u.view === null) subagentLists.delete(id);
		else subagentLists.set(id, u.subagents);
	}
	const prevTasks = taskLists.get(id) ?? EMPTY_TASKS;
	const tasksChanged = !sameJson(prevTasks, u.backgroundTasks);
	if (tasksChanged) {
		if (u.backgroundTasks.length === 0 || u.view === null) taskLists.delete(id);
		else taskLists.set(id, u.backgroundTasks);
	}

	if (changed || subsChanged || tasksChanged) fire(harnessListeners, id);
	if (subsChanged) fire(subagentListeners, id);
	if (tasksChanged) fire(taskListeners, id);
	recomputePermissionIds();

	dispatchEvents(u, id);
	return true;
}

/// Apply one daemon's snapshot. Only that daemon's keys are touched: another
/// daemon's records, lists and seqs stay as they are.
export function applySnapshot(daemon: DaemonId, us: readonly PhaseUpdate[]): void {
	for (const u of us) applyUpdate({ ...u, daemon });
}

export const phaseMirror = {
	get: (id: HarnessKey): HarnessActivity | null => records.get(id) ?? null,
	ids: (): HarnessKey[] => [...records.keys()],
	subagents: (id: HarnessKey): readonly SubagentEntry[] => subagentLists.get(id) ?? EMPTY_SUBAGENTS,
	backgroundTasks: (id: HarnessKey): readonly BackgroundTaskEntry[] =>
		taskLists.get(id) ?? EMPTY_TASKS,
	permissionIds: (): ReadonlySet<HarnessKey> => permissionIds,
	subscribe: (id: HarnessKey, cb: () => void): (() => void) => addTo(harnessListeners, id, cb),
	subscribeSubagents: (id: HarnessKey, cb: () => void): (() => void) =>
		addTo(subagentListeners, id, cb),
	subscribeTasks: (id: HarnessKey, cb: () => void): (() => void) => addTo(taskListeners, id, cb),
	subscribePermissionIds(cb: () => void): () => void {
		permissionListeners.add(cb);
		return () => {
			permissionListeners.delete(cb);
		};
	},
	subscribeTransitions(cb: TransitionCb): () => void {
		transitionListeners.add(cb);
		return () => {
			transitionListeners.delete(cb);
		};
	},
	subscribeDelegationDeferred(cb: (key: HarnessKey) => void): () => void {
		deferralListeners.add(cb);
		return () => {
			deferralListeners.delete(cb);
		};
	},
	/// Overdue tasks (attach-only excluded) no earlier ceiling notice has
	/// announced; marks them announced. Silent.
	takeUnreportedOverdue(id: HarnessKey): number {
		let seen = announcedOverdue.get(id);
		let n = 0;
		for (const t of taskLists.get(id) ?? EMPTY_TASKS) {
			if (t.fromAttach || !t.overdue || seen?.has(t.taskId)) continue;
			if (!seen) {
				seen = new Set();
				announcedOverdue.set(id, seen);
			}
			seen.add(t.taskId);
			n++;
		}
		return n;
	},
};

/// Test-only: forget everything.
export function resetPhaseMirror(): void {
	records.clear();
	subagentLists.clear();
	taskLists.clear();
	lastSeq.clear();
	announcedOverdue.clear();
	permissionIds = new Set();
}

export interface MirrorDeps {
	listen: (cb: (u: PhaseUpdate) => void) => Promise<UnlistenFn>;
	/// The local daemon's snapshot (no `daemon` argument), untagged.
	snapshot: () => Promise<PhaseUpdate[]>;
	/// The id the snapshot is tagged with.
	localDaemon: () => Promise<DaemonId>;
	delay: (ms: number) => Promise<void>;
	log: (message: string) => void;
	/// Clock for the log throttle; defaults to `Date.now`.
	now?: () => number;
}

const defaultDeps: MirrorDeps = {
	listen: (cb) => listen<PhaseUpdate>(HARNESS_PHASE_EVENT, (e) => cb(e.payload)),
	snapshot: () => invoke<PhaseUpdate[]>("harness_phase_snapshot"),
	localDaemon: resolveLocalDaemonId,
	delay: (ms) => new Promise((r) => setTimeout(r, ms)),
	log: (m) => logToRust("warn", "skein::phase_mirror", m),
};

/// The first this many attempts are `SNAPSHOT_RETRY_MS` apart, then
/// `SNAPSHOT_SLOW_RETRY_MS` for as long as the app runs: the daemon publishes
/// only on change, so a harness sitting in `waiting` appears only through the
/// snapshot.
export const SNAPSHOT_ATTEMPTS = 5;
export const SNAPSHOT_RETRY_MS = 1_000;
export const SNAPSHOT_SLOW_RETRY_MS = 5_000;
export const FAILURE_LOG_INTERVAL_MS = 60_000;

let started: Promise<void> | null = null;
let firstSnapshotApplied = false;
const firstSnapshotListeners = new Set<() => void>();

/// One-shot: `cb` runs once, when the first snapshot has been applied (the
/// records of harnesses that were already settled when the app loaded exist
/// from then on, with no transition to announce them). If that already
/// happened, `cb` is not called; the caller reads the mirror directly. Returns
/// an unsubscribe.
export function onFirstSnapshot(cb: () => void): () => void {
	if (firstSnapshotApplied) return () => {};
	firstSnapshotListeners.add(cb);
	return () => {
		firstSnapshotListeners.delete(cb);
	};
}

function markSnapshotApplied(): void {
	if (firstSnapshotApplied) return;
	firstSnapshotApplied = true;
	const cbs = [...firstSnapshotListeners];
	firstSnapshotListeners.clear();
	for (const cb of cbs) safely(cb);
}

/// Start once at app boot: listen and buffer, fetch the snapshot, apply it,
/// then the buffered events newer than it, then apply live events directly.
/// A failed listen or snapshot is retried for as long as the app runs (events
/// apply live meanwhile). Resolves when the snapshot is in.
export function startPhaseMirror(deps: MirrorDeps = defaultDeps): Promise<void> {
	if (started) return started;
	started = run(deps);
	return started;
}

/// Test-only: allow `startPhaseMirror` to run again.
export function resetPhaseMirrorStart(): void {
	started = null;
	firstSnapshotApplied = false;
	firstSnapshotListeners.clear();
}

async function run(deps: MirrorDeps): Promise<void> {
	const now = deps.now ?? Date.now;
	const lastLogged = new Map<string, number>();
	const logFailure = (kind: string, message: string): void => {
		const at = now();
		const prev = lastLogged.get(kind);
		if (prev !== undefined && at - prev < FAILURE_LOG_INTERVAL_MS) return;
		lastLogged.set(kind, at);
		deps.log(message);
	};
	let buffer: PhaseUpdate[] | null = [];
	const onUpdate = (u: PhaseUpdate): void => {
		if (buffer) buffer.push(u);
		else applyUpdate(u);
	};
	const flushHeld = (): void => {
		const held = buffer ?? [];
		buffer = null;
		for (const u of held) applyUpdate(u);
	};
	const pause = (attempt: number): Promise<void> =>
		deps.delay(attempt < SNAPSHOT_ATTEMPTS ? SNAPSHOT_RETRY_MS : SNAPSHOT_SLOW_RETRY_MS);

	// Listen first. While it keeps failing, still try the snapshot on the same
	// schedule: it carries the records the send gate needs.
	for (let attempt = 1; ; attempt++) {
		try {
			await deps.listen(onUpdate);
			break;
		} catch (e) {
			logFailure("listen", `phase listen failed (attempt ${attempt}): ${String(e)}`);
			try {
				const daemon = await deps.localDaemon();
				applySnapshot(daemon, await deps.snapshot());
				markSnapshotApplied();
			} catch (err) {
				logFailure(
					"snapshot",
					`harness_phase_snapshot failed (attempt ${attempt}): ${String(err)}`,
				);
			}
			await pause(attempt);
		}
	}
	// Listening now: this snapshot covers everything before the listener.
	for (let attempt = 1; ; attempt++) {
		try {
			const daemon = await deps.localDaemon();
			const snap = await deps.snapshot();
			// This daemon's own seq; events of other daemons are not compared to it.
			const snapSeq = snap.reduce((m, u) => Math.max(m, u.seq), -1);
			applySnapshot(daemon, snap);
			const held = buffer ?? [];
			buffer = null;
			// An update the snapshot already covers keeps its transitions (the
			// snapshot carries none) but must not touch state: its harness may
			// have been forgotten since, and applying it would bring it back.
			for (const u of held) {
				if (u.daemon !== daemon || u.seq > snapSeq) applyUpdate(u);
				else announceOnly(u);
			}
			markSnapshotApplied();
			return;
		} catch (e) {
			logFailure("snapshot", `harness_phase_snapshot failed (attempt ${attempt}): ${String(e)}`);
			// Live events apply meanwhile; whatever was buffered goes in now.
			flushHeld();
			await pause(attempt);
		}
	}
}

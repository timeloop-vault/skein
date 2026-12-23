// Harness context sizes (#368). `useHarnessContextSizes(rooms)` is mounted
// once (App) and keeps a module-level store, keyed by harness key, current for
// every claude/opencode harness in the open rooms. Popovers read it through
// `getHarnessContextSize` / `subscribeContextSizes` (imperative) or
// `useHarnessContextSize` (React). A harness with no value has no entry,
// never rendered as 0. The same response carries each harness's last-turn
// model (#342): `getHarnessModel` / `useHarnessModel`.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { applyResponse, CONTEXT_SIZE_KINDS, type ContextSizeRow } from "./contextSize.ts";
import {
	type DaemonId,
	type HarnessKey,
	harnessKeyOfEvent,
	splitHarnessKey,
} from "./daemonKeys.ts";
import { applyModels, type ObservedModel, sessionChanges } from "./harnessModel.ts";
import type { Room } from "./types.ts";

let sizes: ReadonlyMap<HarnessKey, number> = new Map();
// The harness ids tracked by the latest render; a response is checked against
// THIS, not against the set its request was made with.
let tracked: ReadonlySet<HarnessKey> = new Set();
// Newest request sequence issued per harness id (see applyResponse).
const latestSeq = new Map<HarnessKey, number>();
// Its own, so a models-only request never supersedes a size request.
const latestModelSeq = new Map<HarnessKey, number>();
let seqCounter = 0;
const listeners = new Set<() => void>();
let models: ReadonlyMap<HarnessKey, ObservedModel> = new Map();
const modelListeners = new Set<() => void>();

function commit(next: ReadonlyMap<HarnessKey, number>): void {
	if (next === sizes) return;
	sizes = next;
	for (const l of listeners) l();
}

/** Subscribe to any change in the stored sizes; returns the unsubscriber. */
export function subscribeContextSizes(cb: () => void): () => void {
	listeners.add(cb);
	return () => {
		listeners.delete(cb);
	};
}

/** This harness's latest-turn context size, or undefined when unknown. */
export function getHarnessContextSize(harnessId: HarnessKey): number | undefined {
	return sizes.get(harnessId);
}

export function useHarnessContextSize(harnessId: HarnessKey): number | undefined {
	return useSyncExternalStore(subscribeContextSizes, () => sizes.get(harnessId));
}

function commitModels(next: ReadonlyMap<HarnessKey, ObservedModel>): void {
	if (next === models) return;
	models = next;
	for (const l of modelListeners) l();
}

function subscribeHarnessModels(cb: () => void): () => void {
	modelListeners.add(cb);
	return () => {
		modelListeners.delete(cb);
	};
}

/** The model this harness's last turn used, or undefined when unknown. */
export function getHarnessModel(harnessId: HarnessKey): ObservedModel | undefined {
	return models.get(harnessId);
}

export function useHarnessModel(harnessId: HarnessKey): ObservedModel | undefined {
	return useSyncExternalStore(subscribeHarnessModels, () => models.get(harnessId));
}

// Not handled, on purpose: after a harness restarts into a new session, or
// after /clear or a compaction, the previous value stays until that harness's
// next turn ends. The next turn_cost row replaces it, and turn_cost rows carry
// no session we can compare cheaply (opencode's timestamp is 0).
//
// An invoke failure likewise keeps a previously shown value rather than
// clearing it: a transient db error should not blank the UI, and a harness
// never shows 0 for a missing value.
async function refresh(keys: HarnessKey[], modelsOnly = false): Promise<void> {
	// One request per daemon: the db is the daemon's, and its ids are bare.
	const byDaemon = new Map<DaemonId, { keys: HarnessKey[]; ids: string[] }>();
	for (const key of keys) {
		const { daemon, harnessId } = splitHarnessKey(key);
		const group = byDaemon.get(daemon) ?? { keys: [], ids: [] };
		group.keys.push(key);
		group.ids.push(harnessId);
		byDaemon.set(daemon, group);
	}
	await Promise.all(
		[...byDaemon].map(async ([daemon, group]) => {
			const issued = new Map<HarnessKey, number>();
			for (const key of group.keys) {
				const seq = ++seqCounter;
				if (!modelsOnly) latestSeq.set(key, seq);
				latestModelSeq.set(key, seq);
				issued.set(key, seq);
			}
			try {
				const rows = await invoke<ContextSizeRow[]>("db_harness_context_sizes", {
					daemon,
					harnessIds: group.ids,
				});
				// A models-only request's numbers are never in `latestSeq`, so
				// this leaves the sizes alone.
				commit(applyResponse(daemon, sizes, latestSeq, issued, tracked, rows));
				commitModels(applyModels(daemon, models, latestModelSeq, issued, tracked, rows));
			} catch (err) {
				console.warn("[skein] db_harness_context_sizes failed:", err);
			}
		}),
	);
}

interface ActionEvent {
	/** The daemon that wrote the row (#986). */
	daemon?: string | null;
	harnessId: string;
	kind: string;
}

/** Mount once with the open rooms. */
export function useHarnessContextSizes(rooms: readonly Room[]): void {
	// JSON of the tracked harness keys: ids may contain any character, so no
	// delimiter scheme; a stable primitive to key effects on.
	const key = JSON.stringify(
		rooms.flatMap((r) =>
			r.harnesses.filter((h) => CONTEXT_SIZE_KINDS.has(h.kind)).map((h) => h.key),
		),
	);
	const ids = useMemo(() => JSON.parse(key) as HarnessKey[], [key]);
	const sessionKey = JSON.stringify(
		rooms.flatMap((r) =>
			r.harnesses.filter((h) => h.kind === "opencode").map((h) => [h.key, h.sessionId ?? ""]),
		),
	);
	const sessions = useRef<ReadonlyMap<HarnessKey, string>>(new Map());

	useEffect(() => {
		tracked = new Set(ids);
		const kept = new Map([...sizes].filter(([id]) => tracked.has(id)));
		if (kept.size !== sizes.size) commit(kept);
		const keptModels = new Map([...models].filter(([id]) => tracked.has(id)));
		if (keptModels.size !== models.size) commitModels(keptModels);
		if (ids.length > 0) void refresh(ids);
	}, [ids]);

	// #342: after /new the daemon answers for the new session, which may have
	// no turn yet, so the old session's model is dropped before asking.
	useEffect(() => {
		const next = new Map(JSON.parse(sessionKey) as [HarnessKey, string][]);
		const { refetch, stale } = sessionChanges(sessions.current, next);
		sessions.current = next;
		if (stale.some((k) => models.has(k))) {
			commitModels(new Map([...models].filter(([id]) => !stale.includes(id))));
		}
		if (refetch.length > 0) void refresh(refetch, true);
	}, [sessionKey]);

	useEffect(() => {
		const unlisten = listen<ActionEvent>("harness-action", (e) => {
			const a = e.payload;
			if (a.kind !== "turn_cost") return;
			const hk = harnessKeyOfEvent("harness-action event", a.daemon, a.harnessId);
			if (hk !== null && tracked.has(hk)) void refresh([hk]);
		});
		return () => {
			void unlisten.then((f) => f());
		};
	}, []);
}

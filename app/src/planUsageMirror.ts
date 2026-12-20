// Mirrors the daemon's last plan-usage report (#900). Listen first, then ask
// for the snapshot; the newer `reportedAtMs` wins, so a snapshot answering
// late can never overwrite a fresher event. After the daemon connection comes
// back the snapshot is asked for again and replaces the value outright.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";
import { DAEMON_STATE_EVENT, type DaemonIdentity, type DaemonState } from "./daemonState.ts";
import { logToRust } from "./frontendLog.ts";
import { isLocalDaemonEvent, localDaemonId } from "./localDaemon.ts";
import type { PlanUsage } from "./planUsage.ts";

export const PLAN_USAGE_EVENT = "skein://plan-usage";

export function createPlanUsageMirror() {
	let current: PlanUsage | null = null;
	const subs = new Set<() => void>();
	return {
		get: (): PlanUsage | null => current,
		set(next: PlanUsage): void {
			if (current && next.reportedAtMs < current.reportedAtMs) return;
			current = next;
			for (const s of [...subs]) s();
		},
		/// A snapshot taken after a reconnect: the new daemon is the authority,
		/// so it replaces the value even when null or older.
		replace(next: PlanUsage | null): void {
			current = next;
			for (const s of [...subs]) s();
		},
		subscribe(cb: () => void): () => void {
			subs.add(cb);
			return () => {
				subs.delete(cb);
			};
		},
	};
}

/// A `daemon-state` payload about a remote host (an absent flag = local).
export function isRemoteState(s: Partial<DaemonIdentity>): boolean {
	return s.isLocal === false;
}

export const planUsageMirror = createPlanUsageMirror();

let started: Promise<void> | null = null;

/// Idempotent. Never throws: a failed snapshot leaves the state unknown.
export function startPlanUsageMirror(): Promise<void> {
	if (started) return started;
	started = (async () => {
		try {
			await listen<PlanUsage & { daemon?: string }>(PLAN_USAGE_EVENT, (e) => {
				if (isLocalDaemonEvent(e.payload.daemon, localDaemonId())) planUsageMirror.set(e.payload);
			});
			// A new daemon generation (skeind restarted or the link came back)
			// has its own report, so ask again and replace what we hold.
			let generation: number | null = null;
			let wasDown = false;
			await listen<DaemonState & Partial<DaemonIdentity>>(DAEMON_STATE_EVENT, (e) => {
				const s = e.payload;
				// A remote host's connection state says nothing about the local daemon.
				if (isRemoteState(s)) return;
				if (s.state !== "connected") {
					wasDown = true;
					return;
				}
				const changed = wasDown || (generation !== null && s.generation !== generation);
				wasDown = false;
				generation = s.generation;
				if (!changed) return;
				invoke<PlanUsage | null>("plan_usage_snapshot")
					.then((snap) => planUsageMirror.replace(snap))
					.catch((err) =>
						logToRust("warn", "skein::plan_usage", `plan usage resnapshot failed: ${String(err)}`),
					);
			});
			const snap = await invoke<PlanUsage | null>("plan_usage_snapshot");
			if (snap) planUsageMirror.set(snap);
		} catch (e) {
			logToRust("warn", "skein::plan_usage", `plan usage mirror failed: ${String(e)}`);
		}
	})();
	return started;
}

export function usePlanUsage(): PlanUsage | null {
	return useSyncExternalStore(planUsageMirror.subscribe, planUsageMirror.get);
}

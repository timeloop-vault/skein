// #625: the binding between Hermes shell hooks and the webview (L2c-3).
// Since #732 the daemon's phase machine hears the hooks itself; the
// decisions that remain live in `hermesHookAdapter.ts` and this file applies
// them: session claim/capture and the Rust action-extraction attach.
// Attached only when `harness_ensure_running` reported `hermesHooks: true`.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isDaemonGoneError } from "./daemonGone.ts";
import { type HarnessKey, harnessKeyOfEvent, splitHarnessKey } from "./daemonKeys.ts";
import { markClaimed, releaseHermesCapture } from "./hermesCapture.ts";
import {
	type HermesAdapterState,
	type HermesEffect,
	type HermesHookEvent,
	initialHermesState,
	reduceHermesHook,
} from "./hermesHookAdapter.ts";

export const HERMES_HOOK_EVENT = "skein://harness-hermes-hook";

export interface HermesBindingDeps {
	call: (cmd: string, args: Record<string, unknown>) => Promise<unknown>;
}

const defaultDeps: HermesBindingDeps = {
	call: (cmd, args) => invoke(cmd, args),
};

export interface HermesBindingParams {
	harnessKey: HarnessKey;
	roomId: string;
	hermesProfile?: string | null | undefined;
	/** Session id bound at spawn (a resume), else undefined. */
	boundSessionId?: string | undefined;
	/** The harness's current session id (live). */
	getSessionId: () => string | undefined;
	/** Same path hermesCapture feeds; used for the id on_session_start reports. */
	onSessionCaptured?: ((sessionId: string) => void) | undefined;
}

export interface HermesBinding {
	handle(ev: HermesHookEvent): void;
	dispose(): void;
}

const warn = (what: string, harnessId: string) => (err: unknown) => {
	const msg = err instanceof Error ? err.message : String(err);
	console.warn(`[skein] ${what} failed for ${harnessId}:`, msg);
};

export function createHermesBinding(
	p: HermesBindingParams,
	deps: HermesBindingDeps = defaultDeps,
): HermesBinding {
	const { daemon, harnessId } = splitHarnessKey(p.harnessKey);
	let state: HermesAdapterState = initialHermesState;
	let attachedFor: string | undefined;
	let disposed = false;

	const attachActions = (sessionId: string | null) => {
		if (!sessionId || sessionId === attachedFor) return;
		// A session known at spawn was resumed; its prior spend is not this turn's.
		const resumed = attachedFor === undefined && sessionId === p.boundSessionId;
		attachedFor = sessionId;
		const args = {
			daemon,
			harnessId,
			roomId: p.roomId,
			sessionId,
			hermesProfile: p.hermesProfile ?? null,
			resumed,
		};
		void deps.call("hermes_actions_attach", args).catch(warn("hermes_actions_attach", harnessId));
	};
	attachActions(p.boundSessionId ?? null);

	const apply = (e: HermesEffect) => {
		switch (e.kind) {
			case "sessionStarted":
				if (e.sessionId) {
					// The hook's id is authoritative: claim it and stop the
					// poll so no other pending harness (or a late tick) can
					// take or overwrite it.
					markClaimed(e.sessionId);
					releaseHermesCapture(p.harnessKey);
					if (e.changed) p.onSessionCaptured?.(e.sessionId);
				}
				attachActions(e.sessionId);
				return;
			case "turnEnded":
				void deps
					.call("hermes_actions_turn_end", { daemon, harnessId })
					.catch(warn("hermes_actions_turn_end", harnessId));
				return;
		}
	};

	return {
		handle(ev) {
			if (disposed) return;
			const out = reduceHermesHook(state, ev, { currentSessionId: p.getSessionId() });
			state = out.state;
			for (const e of out.effects) apply(e);
		},
		dispose() {
			if (disposed) return;
			disposed = true;
			void deps.call("hermes_actions_detach", { daemon, harnessId }).catch((err: unknown) => {
				if (!isDaemonGoneError(err)) warn("hermes_actions_detach", harnessId)(err);
			});
		},
	};
}

// One app-level listener dispatching by harness id (the shape of
// useHarnessHookEvents), installed with the first binding and removed with
// the last.
const bindings = new Map<HarnessKey, HermesBinding>();
let unlisten: Promise<UnlistenFn> | null = null;

export const dispatchHermesHook = (ev: HermesHookEvent): void => {
	const key = harnessKeyOfEvent("hermes hook event", ev.daemon, ev.harnessId);
	if (key !== null) bindings.get(key)?.handle(ev);
};

/// Attach the Hermes hook adapter for a PTY spawned with working hooks.
/// Returns the detach (idempotent). A newer attach for the same harness
/// replaces the older.
export function attachHermesEvents(p: HermesBindingParams, deps?: HermesBindingDeps): () => void {
	bindings.get(p.harnessKey)?.dispose();
	const binding = createHermesBinding(p, deps);
	bindings.set(p.harnessKey, binding);
	unlisten ??= listen<HermesHookEvent>(HERMES_HOOK_EVENT, (e) => dispatchHermesHook(e.payload));
	return () => {
		binding.dispose();
		if (bindings.get(p.harnessKey) === binding) bindings.delete(p.harnessKey);
		if (bindings.size === 0 && unlisten) {
			const u = unlisten;
			unlisten = null;
			void u.then((f) => f());
		}
	};
}

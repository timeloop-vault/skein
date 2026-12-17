// L2c event-adapter attach for a freshly live PTY, split out of
// useTerminalSpawn.ts (#459).

import type { HarnessKey } from "./daemonKeys.ts";
import {
	attachClaudeEvents,
	attachOpencodeEvents,
	hasClaudeTranscriptTail,
} from "./harnessEvents.ts";
import { attachHermesEvents } from "./harnessEventsHermes.ts";
import { isHermesProgram, markClaimed, startHermesCapture } from "./hermesCapture.ts";
import { effectiveSessionId } from "./reportedSessions.ts";
import type { HarnessKind } from "./types.ts";

export interface AdapterAttach {
	harnessKey: HarnessKey;
	roomId: string;
	cwd: string;
	harnessKind: HarnessKind;
	/** argv[0] actually spawned (a post-exit shell is not hermes). */
	program: string | undefined;
	/** #627: the harness's Hermes profile (`undefined` = no `-p`). */
	hermesProfile?: string | undefined;
	/** #625: `harness_ensure_running` reported working Hermes status hooks. */
	hermesHooks?: boolean;
	sessionId: string | undefined;
	/** #763: the pane runs its tool; false = unclaimed post-exit shell. */
	runsTool: boolean;
	/** #851: first view attach of this process (by `spawnedAtMs`, not
	 *  `started`); false = re-attached to one already seen, which may genuinely
	 *  be mid-turn (#336). */
	freshProcess: boolean;
	/** The process's spawn time (the daemon's, else taken before the call). */
	spawnedAtMs: number;
	opencodePort: number | undefined;
	/** #677: opencode v2 sidecar generation; set = v2 SSE adapter. */
	opencodeSidecarGeneration?: number | undefined;
	onSessionCaptured: ((sessionId: string) => void) | undefined;
	onSessionFollowed: ((sessionId: string) => void) | undefined;
	sessionIdRef: { current: string | undefined };
	claudeAdapterRef: { current: { detach: () => void; sessionId: string } | null };
}

/** Attach the adapter that fits this harness; returns the opencode
 *  detach (the Claude one lives in `claudeAdapterRef` so the #116
 *  re-point effect can swap it), or null. */
export function attachAdapters(a: AdapterAttach): (() => void) | null {
	const { harnessKey, roomId, cwd, harnessKind, sessionId, opencodePort } = a;
	// L2c-1 attach point: after PTY is alive, hook into the
	// Claude session log for authoritative running/waiting
	// signals. Only fires for Claude harnesses that own a
	// session uuid (chapter 5 `--session-id` pre-allocation).
	// The translator marks the activity store authoritative
	// once Rust confirms attach; until then L2a keeps
	// ticking, so a slow attach is a graceful degradation.
	// #763: not in the post-exit shell — the old session's transcript is not live.
	if (a.runsTool && hasClaudeTranscriptTail(harnessKind, a.sessionIdRef.current)) {
		const attachedSessionId = a.sessionIdRef.current;
		a.claudeAdapterRef.current = {
			// #336: a process just spawned cannot be mid-turn; a re-attached one can.
			detach: attachClaudeEvents(harnessKey, roomId, attachedSessionId, cwd, a.freshProcess),
			sessionId: attachedSessionId,
		};
	}
	// L2c-2: attach the opencode SSE adapter when we have a
	// port (the daemon allocated one (#730) before the
	// spawn argv was finalized). Without a port the adapter
	// can't know where to subscribe — graceful fallback to
	// L2a + the sqlite-poll session-id capture.
	// #677: v2 has no allocated port; Rust reads the sidecar's own port +
	// password from the generation and ignores the port argument (0 here).
	const v2Generation = a.opencodeSidecarGeneration;
	if (harnessKind === "opencode" && (opencodePort !== undefined || v2Generation !== undefined)) {
		return attachOpencodeEvents(
			harnessKey,
			roomId,
			cwd,
			opencodePort ?? 0,
			sessionId,
			a.onSessionCaptured,
			// #116: live, not the `sessionId` closed over above —
			// this harness's session id can change under a
			// long-lived adapter (`/new`, a `/sessions` pick).
			() => effectiveSessionId(harnessKey, a.sessionIdRef.current),
			a.onSessionFollowed,
			v2Generation,
		);
	}
	// #624: Hermes binds its own session id; poll until its row exists.
	if (harnessKind === "hermes" && isHermesProgram(a.program)) {
		const bound = a.sessionIdRef.current;
		// #625: hooks give the phase (L2c-3) and, at the first prompt, the id.
		const detachHooks = a.hermesHooks
			? attachHermesEvents({
					harnessKey,
					roomId,
					hermesProfile: a.hermesProfile,
					boundSessionId: bound,
					getSessionId: () => effectiveSessionId(harnessKey, a.sessionIdRef.current),
					onSessionCaptured: a.onSessionCaptured,
				})
			: null;
		if (bound) markClaimed(bound);
		const stopCapture = bound
			? null
			: startHermesCapture({
					harnessKey,
					cwd,
					spawnedAtMs: a.spawnedAtMs,
					profile: a.hermesProfile ?? null,
					onCapture: (id) => a.onSessionCaptured?.(id),
				});
		if (!detachHooks) return stopCapture;
		return () => {
			stopCapture?.();
			detachHooks();
		};
	}
	return null;
}

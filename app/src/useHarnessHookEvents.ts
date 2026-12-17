// The Claude command-hook events useHarnessNotifications listens to (#459
// split): `harness-session-start` (#273/#116) and its session-end twin, global,
// room-agnostic Tauri events whose payload names the harness. The
// `harness-permission` hook (#86) is the daemon's alone since #732.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { MutableRefObject } from "react";
import { useEffect } from "react";
import { backgroundTasks } from "./backgroundTasks.ts";
import {
	daemonOfHarness,
	type HarnessKey,
	harnessKeyOfEvent,
	type RoomKey,
	roomKey,
} from "./daemonKeys.ts";
import { logBoth } from "./frontendLog.ts";
import { harnessActivity } from "./harnessActivity.ts";
import { followedSession } from "./sessionTracking.ts";
import { releasePersists, shellClaim, shouldReplaceClaim } from "./shellClaim.ts";
import { startupAdoption, startupCandidate } from "./startupAdoption.ts";
import { runAdoptionCheck } from "./startupAdoptionCheck.ts";
import { subagents } from "./subagents.ts";
import { claudeTranscriptStat } from "./transcriptStat.ts";
import type { Room } from "./types.ts";

export function useHarnessHookEvents(
	roomsRef: MutableRefObject<Room[]>,
	replaceHarnessSessionId: (room: RoomKey, harness: HarnessKey, sessionId: string) => void,
	setHarnessShellClaim: (room: RoomKey, harness: HarnessKey, sessionId: string) => void,
	clearHarnessShellClaim: (room: RoomKey, harness: HarnessKey) => void,
) {
	// #318: the shell-mode half of the session-start listener.
	const followShellStart = async (
		room: RoomKey,
		key: HarnessKey,
		current: string | undefined,
		payload: { sessionId: string | null; source: string | null },
	) => {
		const act = harnessActivity.get(key);
		const claimedBusy =
			act?.phase === "running" ||
			act?.phase === "permission" ||
			subagents.workingCount(key) + backgroundTasks.workingCount(key) > 0;
		// Main session mid-turn: a deferral-held `running` after an end of turn
		// has lastTurnSignal "end", so background work alone does not count.
		const mainBusy =
			act?.phase === "permission" ||
			(act?.phase === "running" && act.lastTurnSignal?.kind !== "end");
		let d = shellClaim.onSessionStart(key, current, payload, claimedBusy, mainBusy);
		if (d.kind === "probe-then-replace") {
			// A different-id `startup` while claimed: a nested child (claimed
			// claude busy, transcript real), a phantom's successor, or a new
			// claude after a lost SessionEnd (claimed claude idle).
			const claimedId = d.claimedId;
			const exists = d.claimedBusy
				? await invoke<boolean>("claude_session_exists", {
						daemon: daemonOfHarness(key),
						id: claimedId,
					}).catch(() => true)
				: false;
			// The claim or stored id may have moved during the probe.
			const stored = roomsRef.current
				.find((r) => r.key === room)
				?.harnesses.find((x) => x.key === key)?.sessionId;
			if (shellClaim.claimedId(key) !== claimedId || stored !== current) return;
			if (!shouldReplaceClaim(exists, d.claimedBusy)) {
				console.debug("[skein] ignored startup while claimed (nested child)");
				return;
			}
			shellClaim.replaceClaim(key, d.sessionId);
			d = {
				kind: "follow",
				sessionId: d.sessionId,
				source: "startup",
				claim: true,
				repoint: d.sessionId !== current,
			};
		}
		if (d.kind === "ignore") {
			console.debug("[skein] ignored session-start in shell mode");
			return;
		}
		harnessActivity.noteLaunchSignal(key);
		// #520: persist the claim (and the id, in one update) so a restart
		// can resume it; also covers `repoint: false` (same id).
		if (d.claim) setHarnessShellClaim(room, key, d.sessionId);
		if (d.repoint) {
			if (!d.claim) replaceHarnessSessionId(room, key, d.sessionId);
			// `startup` has no phase source of its own; it reads like a resume.
			const switched = d.source === "clear" || d.source === "fork" ? d.source : "resume";
			harnessActivity.sessionSwitched(key, switched);
		} else {
			// Same id: the tail is already on this file; just drop the one-shot flag.
			shellClaim.consumeFreshProcess(key);
		}
	};

	// #539: probe pending startup candidates against the transcripts on disk.
	const runCheck = () =>
		runAdoptionCheck({
			lookup: (roomId, harnessId) => {
				const room = roomsRef.current.find((r) => r.key === roomId);
				const h = room?.harnesses.find((x) => x.key === harnessId);
				if (!h) return null;
				return { kind: h.kind, sessionId: h.sessionId, cwd: h.cwd ?? room?.cwd };
			},
			isShell: (harnessId) => shellClaim.isShell(harnessId),
			exists: async (daemon, sessionId, cwd) =>
				(await claudeTranscriptStat(daemon, sessionId, cwd)) !== null,
			adopt: (roomId, harnessId, sessionId) => {
				const owner = roomsRef.current.find((r) => r.key === roomId);
				const adopted = owner?.harnesses.find((x) => x.key === harnessId);
				const old = adopted?.sessionId;
				if (owner && adopted) replaceHarnessSessionId(owner.key, adopted.key, sessionId);
				if (adopted) harnessActivity.sessionSwitched(adopted.key, "startup");
				logBoth(
					"info",
					"skein::session",
					`[skein] useHarnessHookEvents: adopted startup session ${sessionId} for harness ${harnessId} (was ${old}; its transcript never appeared) (#539)`,
				);
			},
		});

	// Candidates may arrive before their transcript exists; keep probing.
	// biome-ignore lint/correctness/useExhaustiveDependencies: runCheck only reads refs and stable callbacks, like the listeners here.
	useEffect(() => {
		const t = setInterval(() => {
			if (startupAdoption.harnessIds().length > 0) void runCheck();
		}, 3000);
		return () => clearInterval(t);
	}, []);

	// #273: Claude's `SessionStart` command hook fires this global event
	// the moment its CLI has (re)started — including before any
	// transcript exists, which is exactly the gap that used to leave a
	// freshly spawned harness stuck in `spawning` forever. Room-agnostic
	// like the other listeners here; `noteLaunchSignal` is already
	// a no-op for an id Skein doesn't have a record for.
	//
	// #116: the same hook is the ONLY signal Skein gets that a
	// mid-session `/clear`, in-tool `/resume` or a fork (`/branch`,
	// `/fork`, `--fork-session`, desktop rewind) moved a harness onto a
	// different conversation — Claude's JSONL gives no other sign.
	// `followedSession` (sessionTracking.ts) filters to `source ===
	// "clear"`, `"resume"` or `"fork"` reporting a genuinely different
	// id; when it does, the harness's stored sessionId is overwritten
	// (`replaceHarnessSessionId`, first-writer-wins would never adopt it)
	// so a future resume/reopen picks up the new conversation, and
	// `harnessActivity.sessionSwitched` forgets the old session's
	// subagents/delegation state. Per-pane re-pointing of the live JSONL
	// tail itself happens in LiveTerminal, keyed off the `sessionId`
	// prop — this listener only owns the persisted record.
	//
	// #539: a `startup` with a different id is adopted only once its
	// transcript exists while the bound one does not (`startupAdoption.ts`,
	// probed here and on a 3 s interval) — vs the #78455 phantom. Attribution
	// for which pane the hook fired in comes from `SKEIN_HARNESS_ID` via
	// the `X-Skein-Harness` header, not from anything computed here.
	// biome-ignore lint/correctness/useExhaustiveDependencies: roomsRef comes from useRoomsStore (#19) — a ref, stable across renders, but biome can't prove that through a destructured custom-hook return.
	useEffect(() => {
		const un = listen<{
			daemon?: string;
			roomId: string;
			harnessId: string;
			sessionId: string | null;
			source: string | null;
		}>("skein://harness-session-start", (event) => {
			const { roomId, harnessId, daemon } = event.payload;
			const key = harnessKeyOfEvent("harness-session-start event", daemon, harnessId);
			if (key === null) return;
			// The key names the daemon; the room is on the same one.
			const room = roomKey(daemonOfHarness(key), roomId);
			const h = roomsRef.current.find((r) => r.key === room)?.harnesses.find((x) => x.key === key);
			// #318: a post-exit shell's claude is decided by the claim gate;
			// an ignored event (a nested child) must not touch the phase.
			if (h?.kind === "claude" && shellClaim.isShell(key)) {
				void followShellStart(room, key, h.sessionId, event.payload);
				return;
			}
			harnessActivity.noteLaunchSignal(key);
			if (h?.kind !== "claude") return;
			const next = followedSession(h.sessionId, event.payload);
			if (next !== null) {
				replaceHarnessSessionId(room, key, next.sessionId);
				harnessActivity.sessionSwitched(key, next.source);
				return;
			}
			// #539: a different-id `startup` is not followed from the ping
			// alone; remember it and let the transcripts on disk decide.
			const cand = startupCandidate(h.sessionId, event.payload);
			if (cand !== null && h.sessionId !== undefined) {
				startupAdoption.note(key, room, h.sessionId, cand);
				void runCheck();
			}
		});
		return () => {
			void un.then((f) => f());
		};
	}, []);

	// #318: SessionEnd releases the shell claim so the next claude typed in
	// the same shell can claim. No phase change.
	// biome-ignore lint/correctness/useExhaustiveDependencies: clearHarnessShellClaim only sends a daemon command (releaseShellClaim, #758) and closes over nothing that changes (#520).
	useEffect(() => {
		const un = listen<{
			daemon?: string;
			roomId: string;
			harnessId: string;
			sessionId: string | null;
			reason: string | null;
		}>("skein://harness-session-end", (event) => {
			const { daemon, roomId, harnessId } = event.payload;
			const hk = harnessKeyOfEvent("harness-session-end event", daemon, harnessId);
			if (hk === null) return;
			// Released in memory always; the persisted claim only on a deliberate exit.
			if (shellClaim.onSessionEnd(hk, event.payload) && releasePersists(event.payload.reason)) {
				clearHarnessShellClaim(roomKey(daemonOfHarness(hk), roomId), hk);
			}
		});
		return () => {
			void un.then((f) => f());
		};
	}, []);
}

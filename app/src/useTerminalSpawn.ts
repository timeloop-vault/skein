// useTerminalSpawn — the xterm.js ↔ PTY binding at the heart of
// LiveTerminal: on each mountKey it asks the daemon to start the harness or
// attach to its running process, attaches the L2c event adapters, and
// registers the #238 nudge seam; unmount only detaches (#731). Split out of
// LiveTerminal.tsx (#19); see its header for the PTY↔terminal flows.

import { Channel, invoke } from "@tauri-apps/api/core";
import { useEffect } from "react";
import { claimSettled } from "./claudeRepointPlan.ts";
import { daemonOfHarness } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { defaultEnsureDeps, detachHarness, ensureRunning, type PtyEvent } from "./harnessEnsure.ts";
import { showSessionNotice } from "./opencodeSessionNotice.ts";
import { followOpencodeShell, type OpencodeAdapter } from "./opencodeShellFollow.ts";
import { sendPhaseInput } from "./phaseInput.ts";
import { createPtyInputQueue } from "./ptyInputQueue.ts";
import { forget as forgetLatency, recordEcho } from "./ptyLatency.ts";
import { shellClaim } from "./shellClaim.ts";
import { startFailedBanner } from "./terminalBanners.ts";
import { applyEnsureResult, forgetViewState } from "./terminalEnsureApply.ts";
import { proposeFit } from "./terminalFit.ts";
import { createViewFrames } from "./terminalFramesWiring.ts";
import { attachTerminalInteractions } from "./terminalInteractions.ts";
import { attachOutputGate } from "./terminalOutputVisibility.ts";
import { registerRedrawTarget } from "./terminalRedraw.ts";
import { createXterm, type LinkPolicy } from "./terminalSetup.ts";
import { attachAdapters } from "./terminalSpawnAdapters.ts";
import { agentResolves } from "./terminalSpawnAgent.ts";
import {
	attachCompositionNote,
	createPtyInputSink,
	observeResize,
	registerInputTarget,
	subscribePtyInput,
} from "./terminalSpawnInput.ts";
import type { UseTerminalSpawnParams } from "./terminalSpawnParams.ts";
import { useAttachGate } from "./useAttachGate.ts";
import { useClaudeRepoint } from "./useClaudeRepoint.ts";

export type { UseTerminalSpawnParams };

/** Asks the daemon to start (or attach to) the harness for a (cmd, mountKey)
 *  and detaches from it on unmount / mountKey change, never killing it; also re-points the L2c-1 Claude adapter when
 *  `sessionId` moves under an already-running PTY (#116). Call at the
 *  position `LiveTerminal`'s own mount effect used to sit — the two
 *  `useEffect`s below preserve that original declaration order (the
 *  re-point effect always ran right after the mount effect). */
export function useTerminalSpawn(params: UseTerminalSpawnParams): void {
	const {
		cmd,
		cwd,
		mountKey,
		harnessId,
		harnessKey,
		roomId,
		roomKey,
		harnessKind,
		sessionId,
		agent,
		envProfile,
		hermesProfile,
		onSessionCaptured,
		onSessionFollowed,
		opencodeClaim,
		fontSize,
		containerRef,
		spawnedRef,
		ptyIdRef,
		attachIdRef,
		termRef,
		fitRef,
		frameViewRef,
		hintTimerRef,
		sessionIdRef,
		claudeAdapterRef,
		onShellRequestRef,
		copyOnSelectRef,
		setHint,
		expectCmd,
		expectLaunch,
		runsTool,
		claimSessionId,
	} = params;
	const { runsToolRef, claimRef, liveRef } = useAttachGate(runsTool, claimSessionId);

	// Run only on mountKey changes. cmd / cwd / fontSize are consumed once at
	// first mount (fontSize has its own retune effect); listing them re-ran the
	// effect on every App render's fresh cmd array. Suppress the lint instead.
	// biome-ignore lint/correctness/useExhaustiveDependencies: see comment.
	useEffect(() => {
		const host = containerRef.current;
		if (!host) return;
		if (spawnedRef.current === mountKey) return;
		spawnedRef.current = mountKey;

		const caps = HARNESS_KINDS[harnessKind].capabilities;
		const linkPolicy: LinkPolicy = { mouseClicksDisabled: false };
		const { term, fit } = createXterm(host, fontSize, caps, linkPolicy, cwd, roomKey);
		termRef.current = term;
		fitRef.current = fit;
		// #950: keys typed during the attach wait here; closed wherever no
		// live PTY will take them.
		const input = createPtyInputQueue();
		subscribePtyInput(term, input);
		// #592: every xterm write goes through this gate (hidden = buffered).
		// Created before any other host observer so the reveal flush runs
		// before the refit.
		const { gate, detach: detachGate } = attachOutputGate(term, host);
		// #808: the widget follows the daemon's grid; it only proposes sizes.
		const frameView = createViewFrames({
			term,
			daemon: daemonOfHarness(harnessKey),
			gate,
			propose: () => proposeFit(term, fit),
			ptyIdRef,
			attachIdRef,
			invoke,
		});
		frameViewRef.current = frameView;
		const unregisterRedraw = registerRedrawTarget(harnessKey, frameView);
		const detachComposition = attachCompositionNote(term, harnessKey); // #383
		// Initial focus: the `visible` effect in LiveTerminal.tsx.

		// Post-exit prompt state.
		let phase: "running" | "exited" = "running";

		// Key handling (copy/paste, post-exit prompt, Shift+Enter) and
		// copy-on-select — see terminalInteractions.ts. `phase` and
		// `cancelled` are read there through getters since they're
		// plain closure locals owned by this effect.
		const detachInteractions = attachTerminalInteractions(term, host, {
			harnessKey,
			imagePaste: caps.imagePaste,
			getPhase: () => phase,
			isCancelled: () => cancelled,
			onShellRequestRef,
			sendNewline: () => input.newline(),
			setHint,
			hintTimerRef,
			copyOnSelectRef,
		});

		const channel = new Channel<PtyEvent>();
		channel.onmessage = (ev) => {
			// #490: a killed PTY can still deliver its shutdown redraw after
			// this effect's cleanup ran. Without this guard those chunks
			// land on the respawned harness's fresh activity record and flip
			// `spawning` → `running` before SessionStart can claim it.
			if (cancelled) return;
			if (ev.kind === "data") {
				gate.write(ev.chunk);
				recordEcho(ptyIdRef.current, performance.now()); // #639
				shellFollow?.onOutput(); // #517
			} else if (ev.kind === "exit") {
				handleExit();
			} else {
				frameView.onGrid(ev.rows, ev.cols); // #808
			}
		};

		let cancelled = false;
		let resizeObserver: ResizeObserver | null = null;
		// L2c adapters: see attachAdapters (Claude's lives in `claudeAdapterRef`
		// so the #116 re-point effect can swap it).
		const opencodeAdapter: { current: OpencodeAdapter | null } = { current: null };
		let shellFollow: ReturnType<typeof followOpencodeShell> | null = null;
		// #238: this harness's `harnessInput` entry; live PTY only, never a dead one.
		let detachInputTarget: (() => void) | null = null;
		let stopOtherAdapter: (() => void) | null = null; // Hermes capture (#624) + opencode v2 SSE (#677), not #517's v1 opencodeAdapter; unmount only
		let sidecarGeneration: number | undefined; // #676
		// #731: this mount's attachment (detached on cleanup).
		let attached: { attachId: number | null | undefined } | null = null;

		const handleExit = () => {
			if (cancelled) return;
			phase = "exited";
			liveRef.current = false;
			shellFollow?.dispose();
			if (ptyIdRef.current) forgetLatency(ptyIdRef.current); // #639
			detachInputTarget?.();
			detachInputTarget = null;
			// The writer is gone: stop forwarding keys so Enter reaches our handler.
			input.close();
			// Keep ptyIdRef on the dead entry; the next ensure replaces it. The
			// exit banner and the opencode sidecar line arrive as daemon frames.
		};

		const startPty = async (cmdToSpawn: string[]) => {
			if (cancelled) return;
			shellClaim.noteSpawn(harnessKey, harnessKind, cmdToSpawn[0]); // #318
			const resolved = await agentResolves({
				agent,
				cmdToSpawn,
				harnessKind,
				harnessKey,
				cwd,
				out: gate,
				isCancelled: () => cancelled,
				onRefused: () => {
					phase = "exited";
					input.close();
				},
			});
			if (!resolved || cancelled) return;
			phase = "running";
			const spawnStartedAt = Date.now();
			// #401: re-learned from each attach. A var the user exports inside the
			// post-exit shell is invisible to Rust and not covered.
			linkPolicy.mouseClicksDisabled = false;
			const { rows, cols } = term;
			try {
				// #731: the daemon spawns from the stored record (or reuses the running
				// process); #730: it probes the opencode CLI, starts the sidecar and
				// swaps the argv itself. A failure comes back as this call's rejection.
				const result = await ensureRunning(
					{
						daemon: daemonOfHarness(harnessKey),
						roomId,
						harnessId,
						rows,
						cols,
						envProfile,
						expectCmd,
						expectLaunch,
						onEvent: channel,
					},
					defaultEnsureDeps(() => cancelled),
				);
				if (!result || cancelled) {
					// Detach, never kill: the daemon decides when the process stops.
					if (result) detachHarness(harnessKey, result.attachId);
					return;
				}
				const { id, hermesHooks, mouseClicksDisabled } = result;
				attached = { attachId: result.attachId };
				attachIdRef.current = result.attachId ?? null;
				frameView.noteAttachSize(rows, cols);
				ptyIdRef.current = id;
				liveRef.current = !result.exited;
				if (result.exited) {
					// The `exit` event comes through the channel (exit line + shell
					// prompt); nothing live to feed, so register no input/adapter.
					input.close();
					return;
				}
				const applied = applyEnsureResult({ result, harnessKey, spawnStartedAt });
				const { sidecarGeneration: generation, port, freshProcess } = applied;
				sidecarGeneration = generation;
				showSessionNotice(result, freshProcess, { setHint, hintTimerRef }); // #679
				linkPolicy.mouseClicksDisabled = mouseClicksDisabled;
				// #238: publish this harness to the `harnessInput` seam now
				// that its PTY is live.
				detachInputTarget = registerInputTarget(term, harnessKey, harnessKind, gate);
				// L2c attach point — see terminalSpawnAdapters.ts.
				const detach = attachAdapters({
					harnessKey,
					roomId,
					cwd,
					harnessKind,
					program: cmdToSpawn[0],
					hermesProfile,
					hermesHooks,
					sessionId,
					runsTool: runsToolRef.current && claimSettled(claimRef.current, sessionIdRef.current),
					freshProcess, // #336, #851: a re-attached process may be mid-turn
					spawnedAtMs: applied.spawnedAtMs,
					opencodePort: port,
					opencodeSidecarGeneration: sidecarGeneration,
					onSessionCaptured,
					onSessionFollowed,
					sessionIdRef,
					claudeAdapterRef,
				});
				if (detach && port !== undefined) {
					opencodeAdapter.current = { detach, port };
				} else if (detach && (harnessKind === "hermes" || harnessKind === "opencode"))
					stopOtherAdapter = detach;
				shellFollow?.dispose();
				shellFollow = followOpencodeShell(harnessKind, cmdToSpawn[0], {
					harnessKey,
					roomId,
					cwd,
					ptyIdRef,
					sessionIdRef,
					adapter: opencodeAdapter,
					onSessionCaptured,
					onSessionFollowed,
					claim: opencodeClaim,
					setHint,
					hintTimerRef,
				});
				// After the frames already received: they carry the paste mode.
				const sink = createPtyInputSink(term, harnessKey, id, attachIdRef);
				gate.inOrder(() => input.goLive(sink));
				// Hidden, steady output restarts the idle timer: input would wait for reveal.
				gate.flush();
				if (!resizeObserver) resizeObserver = observeResize(host, frameView);
			} catch (err: unknown) {
				if (cancelled) return;
				gate.write(startFailedBanner(err));
				phase = "exited";
				input.close();
				// The daemon produced no child: tell it, so the status bar / tab
				// dot don't sit on spawning.
				sendPhaseInput(harnessKey, { kind: "startFailed" });
			}
		};

		void startPty(cmd);

		return () => {
			cancelled = true;
			detachComposition();
			input.close();
			resizeObserver?.disconnect();
			// L2c-1: detach the adapter first so it stops reading the JSONL;
			// the process itself keeps running (#731) and a later mount re-attaches.
			claudeAdapterRef.current?.detach();
			claudeAdapterRef.current = null;
			shellFollow?.dispose();
			opencodeAdapter.current?.detach();
			stopOtherAdapter?.();
			detachInputTarget?.();
			// Key handling + copy-on-select cleanup — see
			// terminalInteractions.ts.
			detachInteractions();
			const id = ptyIdRef.current;
			if (id) forgetLatency(id); // #639
			// Detach, never kill (#731): the daemon stops a harness when its record
			// goes away or its room is archived; a restart is the daemon's (#759).
			if (attached) detachHarness(harnessKey, attached.attachId);
			detachGate();
			term.dispose();
			termRef.current = null;
			fitRef.current = null;
			unregisterRedraw();
			frameView.dispose();
			frameViewRef.current = null;
			attachIdRef.current = null;
			spawnedRef.current = null;
			ptyIdRef.current = null;
			liveRef.current = false;
			forgetViewState(harnessKey);
		};
	}, [mountKey]);
	// #116 re-point effect: see useClaudeRepoint.ts.
	useClaudeRepoint({
		sessionId,
		harnessKind,
		runsTool,
		claimSessionId,
		liveRef,
		harnessKey,
		roomId,
		cwd,
		claudeAdapterRef,
	});
}

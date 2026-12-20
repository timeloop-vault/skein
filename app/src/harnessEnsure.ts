// The terminal's one start call (#731): `harness_ensure_running` makes the
// daemon spawn the harness from its stored RECORD (or reuse the process it
// already runs) and attaches this view's channel to it. The view passes the
// cmd and launch mode it mounted with only as `expectCmd` / `expectLaunch`
// (#752), an expectation the daemon refuses with `stale_record` when the
// record differs - a launch mismatch uses the same code, so the same retry.

import { type Channel, invoke } from "@tauri-apps/api/core";
import { quietWhenDaemonGone } from "./daemonGone.ts";
import { type DaemonId, type HarnessKey, splitHarnessKey } from "./daemonKeys.ts";
import { pageGenArg } from "./pageBoot.ts";
import type { LaunchMode, OpencodeVersion } from "./types.ts";

export type PtyEvent =
	| { kind: "data"; chunk: string }
	| { kind: "exit"; code: number | null }
	// The daemon's grid size, in stream order with the data (#760, #808).
	| { kind: "grid"; rows: number; cols: number };

/** #679: `sessionId` is the OLD stored id that was not resumed. */
export interface SessionNotice {
	kind: "v1SessionUnderV2" | "v2SessionUnderV1";
	sessionId: string;
}

/** `harness_ensure_running`'s resolved value. */
export interface EnsureResult {
	/** false = a process for this harness already existed; the view only attached. */
	started: boolean;
	id: string;
	/** Whether #215's config injection was non-empty for this spawn. */
	injected: boolean;
	/** #625: a Hermes harness whose status hooks are installed and approved. */
	hermesHooks: boolean;
	/** `CLAUDE_CODE_DISABLE_MOUSE_CLICKS` is truthy in the child's env (#401). */
	mouseClicksDisabled: boolean;
	/** #615: the env profile actually applied (`null` = none). */
	envProfile: string | null;
	sidecarGeneration: number | null;
	/** #754: the port the daemon picked for this spawn of an opencode v1 harness;
	 *  null/absent otherwise (other kinds, shell launch, v2, failed pick). */
	opencodePort?: number | null;
	/** #848: epoch ms taken just before the daemon spawned this process; the
	 *  same value on every later ensure of it. Absent from older daemons. */
	spawnedAtMs?: number | null;
	opencodeVersion: OpencodeVersion | null;
	sessionId: string | null;
	/** #679: the stored session id was dropped (not resumed). */
	sessionDropped?: boolean;
	/** #679: why, when the id belongs to the other opencode major version. */
	sessionNotice?: SessionNotice | null;
	/** The process was already dead: its `exit` event comes through the channel. */
	exited: boolean;
	exitCode?: number | null;
	/** Names this attachment, so a late detach cannot blank a newer mount. */
	attachId?: number | null;
}

export interface EnsureArgs {
	/** The daemon the harness lives on (#986); roomId and harnessId stay bare. */
	daemon: DaemonId;
	roomId: string;
	harnessId: string;
	rows: number;
	cols: number;
	/** #615: the harness's override; undefined = follow the global one. */
	envProfile: string | undefined;
	/** The stored record's tool argv and launch mode (#752); `cmd` is never the shell's. */
	expectCmd: string[];
	expectLaunch: LaunchMode;
	onEvent: Channel<PtyEvent>;
}

/** The view went away. Never kills; with an `attachId` the daemon clears the
 *  output sink only if that attachment is still the current one. */
export function detachHarness(key: HarnessKey, attachId: number | null | undefined): void {
	const { daemon, harnessId } = splitHarnessKey(key);
	void quietWhenDaemonGone(
		invoke("harness_detach", { daemon, harnessId, attachId: attachId ?? null }),
		`harness_detach for ${harnessId}`,
	);
}

export interface EnsureDeps {
	call: (args: Record<string, unknown>) => Promise<EnsureResult>;
	sleep: (ms: number) => Promise<void>;
	isCancelled: () => boolean;
}

/** Total attempts: the retries cover a record that has not reached the
 *  daemon yet (`stale_record` / `unknown_harness`). */
export const ENSURE_ATTEMPTS = 4;
export const ENSURE_BACKOFF_MS = 150;

const RETRYABLE = /^(stale_record|unknown_harness)\b/;

export const errorMessage = (err: unknown): string =>
	err instanceof Error ? err.message : String(err);

export const defaultEnsureDeps = (isCancelled: () => boolean): EnsureDeps => ({
	call: (args) => invoke<EnsureResult>("harness_ensure_running", { ...args, ...pageGenArg() }),
	sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
	isCancelled,
});

/** Ensures the harness runs. On `stale_record` / `unknown_harness`
 *  retries a bounded number of times. Returns null when
 *  `isCancelled` turned true during any await (nothing is left attached unless
 *  a call had already succeeded, which is returned instead). Throws the
 *  daemon's `"<code>: <sentence>"` string as an Error otherwise. */
export async function ensureRunning(
	a: EnsureArgs,
	deps: EnsureDeps = defaultEnsureDeps(() => false),
): Promise<EnsureResult | null> {
	let lastErr: unknown;
	for (let attempt = 1; attempt <= ENSURE_ATTEMPTS; attempt++) {
		if (deps.isCancelled()) return null;
		try {
			return await deps.call({
				daemon: a.daemon,
				roomId: a.roomId,
				harnessId: a.harnessId,
				rows: a.rows,
				cols: a.cols,
				envProfile: a.envProfile ?? null,
				expectCmd: a.expectCmd,
				expectLaunch: a.expectLaunch,
				onEvent: a.onEvent,
			});
		} catch (err) {
			lastErr = err;
			if (!RETRYABLE.test(errorMessage(err)) || attempt === ENSURE_ATTEMPTS) break;
			await deps.sleep(ENSURE_BACKOFF_MS * attempt);
			if (deps.isCancelled()) return null;
		}
	}
	throw lastErr instanceof Error ? lastErr : new Error(String(lastErr));
}

// The parameters of useTerminalSpawn: the props LiveTerminal passes down and
// the refs it shares with its own effects. Split out of useTerminalSpawn.ts to
// keep that file under the size limit (#452).

import type { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";
import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import type { ShellClaimSink } from "./opencodeShellClaim.ts";
import type { ShellStartResult } from "./postExitShell.ts";
import type { FrameView } from "./terminalFrames.ts";
import type { HarnessKind, LaunchMode } from "./types.ts";

export interface UseTerminalSpawnParams {
	cmd: string[];
	cwd: string;
	// Stable identity for the spawn — used so React's StrictMode
	// double-invocation in dev doesn't spawn twice.
	mountKey: string;
	harnessId: string;
	/** The same harness as a mirror key (#986). */
	harnessKey: HarnessKey;
	roomId: string;
	/** The same room as a key (#986). */
	roomKey: RoomKey;
	harnessKind: HarnessKind;
	sessionId: string | undefined;
	agent: string | undefined;
	/** #615: read at spawn time only (effect deps are [mountKey]). */
	envProfile: string | undefined;
	/** #627: scopes Hermes session capture to this harness's profile. */
	hermesProfile: string | undefined;
	onSessionCaptured: ((sessionId: string) => void) | undefined;
	onSessionFollowed: ((sessionId: string) => void) | undefined;
	opencodeClaim: ShellClaimSink | undefined;
	fontSize: number;
	containerRef: { current: HTMLDivElement | null };
	spawnedRef: { current: string | null };
	ptyIdRef: { current: string | null };
	/** #808: this mount's attach id; rides on every pty_write / pty_resize. */
	attachIdRef: { current: number | null };
	termRef: { current: Terminal | null };
	fitRef: { current: FitAddon | null };
	/** #808: this mount's frame view, for LiveTerminal's font-size effect. */
	frameViewRef: { current: FrameView | null };
	hintTimerRef: { current: ReturnType<typeof setTimeout> | null };
	sessionIdRef: { current: string | undefined };
	claudeAdapterRef: { current: { detach: () => void; sessionId: string } | null };
	onShellRequestRef: { current: () => Promise<ShellStartResult> };
	/** The stored record's tool argv + launch mode: the daemon's expectation (#752). */
	expectCmd: string[];
	expectLaunch: LaunchMode;
	/** #763: the harness runs its tool (not an unclaimed post-exit shell). */
	runsTool: boolean;
	claimSessionId: string | undefined;
	copyOnSelectRef: { current: boolean };
	setHint: (hint: string | null) => void;
}

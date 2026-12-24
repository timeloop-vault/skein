import type { HarnessKey } from "./daemonKeys.ts";
import type { DesignDevice } from "./designDevice.ts";

// The Harness record and its sub-types. Re-exported from ./types.ts.

// `files` (#49 phase A) is the first non-process kind: a browse/edit
// surface living in the harness body slot. Kind-specific behaviour
// should branch on `HARNESS_KINDS[kind].capabilities`, not on kind
// string comparisons.
export type HarnessKind =
	| "claude"
	| "opencode"
	| "copilot"
	| "hermes"
	| "byoh"
	| "files"
	| "design"
	| "remote";

// "permission" (#86) is a harder stop than "waiting": the harness is
// blocked on an approval dialog, not merely at end-of-turn awaiting a
// fresh prompt. Kept as its own Status (not folded into "waiting") so
// every notification surface can tell the two apart without reaching
// into harnessActivity's ActivityPhase.
export type Status = "running" | "waiting" | "permission" | "idle" | "error" | "exited";

/** #568: where a `remote` harness runs. `session` is the stable
 *  tmux session name minted at creation; `tool` is a remote shell
 *  command line (default "claude"), e.g. "opencode" or
 *  "~/.local/bin/claude". */
export interface RemoteSpec {
	host: string;
	tool: string;
	session: string;
	dir?: string;
}

/** The harness as the daemon sends it and as commands send it back: no key (#986). */
export interface WireHarness {
	id: string;
	kind: HarnessKind;
	name: string;
	status: Status;
	model: string;
	tokens: string;
	live?: boolean;
	cmd?: string[];
	cwd?: string;
	// #568: set only on kind "remote". See RemoteSpec.
	remote?: RemoteSpec;
	// Conversation id assigned by the underlying tool. For Claude this
	// is pre-allocated by Skein at spawn time via `--session-id <uuid>`
	// (chapter 5 phase 2a). For opencode it's captured after spawn from
	// the session table (phase 2b). Undefined for fresh harnesses, for
	// kinds without a resume concept (copilot, shell), and for legacy
	// harnesses created before the field existed.
	sessionId?: string;
	// Which agent this harness runs as — exactly what follows
	// `--agent`, namespace included (#247). Only meaningful for kinds
	// whose `capabilities.agents` is true.
	//
	// **Absent is a choice, not a gap.** It means "let the tool's own
	// `agent` setting decide", which is what every harness created
	// before this field did and what the picker's `(default)` row
	// selects. Optional per the post-v0.2.5 field policy: a required
	// field makes every stored room blob unparseable.
	//
	// The record is authoritative, so the daemon (crates/skein-daemon/src/harness_argv/) re-passes it. Claude's
	// `--resume` restores the session's *own* agent when no flag is
	// given (measured on #219), so omitting it here would silently
	// resurrect whatever the conversation started as.
	agent?: string;
	// #627: the Hermes profile this harness runs in (`-p <name>`). Absent
	// = no flag, so a harness created before #627 keeps running on
	// Hermes' root/active profile and its stored session still resumes.
	// "skein" is Skein's own profile (#626); "default" is Hermes' root
	// profile; anything else is one of the user's own profiles under
	// `<root>/profiles/`. Only meaningful for kind `hermes`.
	hermesProfile?: string;
	// #615: per-harness env profile override. Absent = follow the global
	// active profile. Applies at the next spawn, never to a live PTY.
	envProfile?: string;
	// #433: a `design` harness's chosen preview entry — a worktree-
	// relative, `/`-separated path to an .html/.htm file. Absent until
	// one is picked (or the only one is auto-picked).
	designEntry?: string;
	// #528: a `design` harness's device setting (viewport preset/custom
	// size, orientation, DPR override). Absent = None (fills the pane).
	// Rust round-trips it opaquely (`design_device: Option<Value>`); the
	// frontend validates on read via `normalizeDevice`.
	designDevice?: DesignDevice;
	// #759, daemon-owned (a client PatchHarness is refused for them): whether
	// the harness should run (absent = running) and the restart counter
	// RestartHarness bumps (absent = 0). The terminal's mountKey folds
	// restartGen in; the daemon restarts the process when it changes.
	desiredRun?: "running" | "stopped";
	restartGen?: number;
	// #937, daemon-owned: how the harness is fronted (absent = pty). Only the
	// setHarnessFrontEnd intent writes it; only meaningful for kind claude.
	frontEnd?: "pty" | "structured";
	// #842, daemon-owned and read-only here (the app never sends it): the last
	// terminal size a view set. A daemon start with no view spawns at it.
	lastSize?: { rows: number; cols: number };
	// #963, daemon-owned and read-only here: saved structured-session options.
	sessionOptions?: Record<string, string>;
	// Whether this harness has attention-worthy updates (working →
	// idle/exited/waiting, or an API error) that happened while it was
	// *not* the harness the user was viewing. Capped at 1 — a boolean
	// "has unviewed updates", not a running count (#159): the magnitude
	// was never used meaningfully and accumulated unbounded over a long
	// session. Cleared the moment the harness becomes the active harness
	// in the active room. Room.badge sums across harnesses (derived at
	// render time) = number of harnesses needing attention. Persisted to
	// sqlite so badges survive a Skein restart — they represent "things
	// you haven't looked at yet", and a restart doesn't change that.
	// Epic #50 L5a.
	pendingNotifications?: number;
	// #411: set when the `open_harness` agent verb added this harness
	// (absent for every harness created through "+ harness"/New room by
	// hand). Same shape and same optionality as `Room.closedBy` —
	// `harnessId` is absent when the caller's `X-Skein-Harness` header
	// was empty. `#[serde(default)]` on the Rust side per the
	// post-v0.2.5 field policy: an old blob has no opinion here.
	createdBy?: {
		roomId: string;
		harnessId?: string;
	};
	// #520: the session a post-exit shell's re-bound CLI is running
	// (#318). Kind-agnostic; `port` is reserved for opencode (#517).
	// Absent = no live claim. Resume honours it only while it still
	// equals `sessionId` (see the daemon's harness_argv resume).
	shellClaim?: ShellClaim;
	// Whether the pane runs the tool or its post-exit shell (#752). Absent =
	// the tool. `cmd` stays the TOOL's argv either way; the daemon derives the
	// spawn argv from this. Read through `spawnArgv` / `launchOf`.
	launch?: LaunchMode;
	// #675 (epic #674): the opencode version seen at the last spawn. Absent =
	// unknown / never probed, which means v1. Resume needs it because v1 and
	// v2 session ids look alike. Not structural for the save scheduler.
	opencodeVersion?: OpencodeVersion;
}

/** The client harness (#986): the wire harness plus the daemon-qualified key. */
export interface Harness extends WireHarness {
	key: HarnessKey;
}

export interface OpencodeVersion {
	major: number;
	version: string;
}

/** How a harness's pane launches (#752). Mirrors skein-proto's `LaunchMode`. */
export type LaunchMode = { mode: "tool" } | { mode: "shell"; argv: string[] };
export type ShellClaim = { sessionId: string; port?: number };

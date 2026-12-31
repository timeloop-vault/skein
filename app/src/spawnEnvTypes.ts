// ── Spawn environment (issues #72, #3, #1) ─────────────────────────
//
// Mirrors `crates/skein-daemon/src/spawn_settings.rs`. Unlike every other
// Skein setting these do NOT live in localStorage: Rust reads them at
// spawn time and kicks off the shell probe during setup(), before a
// webview exists to be asked. See the module doc comment for why.

import type { ContextLimitRule } from "./contextLimits.ts";

export type { ContextLimitRule };

/** How hard Skein works to reproduce the user's interactive environment. */
export type CaptureMode = "login-interactive" | "login" | "none";

export interface EnvVar {
	key: string;
	value: string;
}

/** One line of an env profile: set `key=value`, or (`unset`) remove the
 *  variable even if the login shell exported it. */
export interface EnvProfileVar {
	key: string;
	value: string;
	unset: boolean;
}

/** A named set of env edits, layered over the global extra variables. */
export interface EnvProfile {
	name: string;
	vars: EnvProfileVar[];
}

export interface ToolGroups {
	review: boolean;
	mail: boolean;
	rooms: boolean;
	directory: boolean;
	design: boolean;
}

/** Per-project overrides (mirrors the daemon's `projects` map values). */
export interface ProjectSettings {
	/** Absent = use the default `signoffRequired`. */
	signoffRequired?: boolean;
	/** Display only: the folder name when the choice was made. */
	name?: string;
}

export interface SpawnSettings {
	schema: number;
	/** Default `--agent` per harness kind (#248, daemon-owned since #730).
	 *  Absent until the daemon owns it. */
	defaultAgents?: Record<string, string>;
	/** Named env profiles. Absent in old persisted payloads. */
	envProfiles?: EnvProfile[];
	/** The one profile applied at spawn; `null`/absent = none. */
	activeEnvProfile?: string | null;
	/** Absolute path to a shell binary. `null` = resolve from `$SHELL`. */
	shell: string | null;
	capture: CaptureMode;
	pathPrepend: string[];
	extraEnv: EnvVar[];
	stripHostEnv: boolean;
	/** Hand Claude Code the shipped Skein plugin, which registers the
	 *  review MCP server (#215). */
	injectClaudePlugin: boolean;
	/** Point opencode at the shipped config, same server (#215). */
	injectOpencodeConfig: boolean;
	/** Keep Skein's MCP entry in Skein's own Hermes profile (#626). */
	injectHermesConfig: boolean;
	/** Which MCP tool groups agents see (#534). Every group defaults to
	 *  true; an object or key missing from an older file also means true. */
	toolGroups?: Partial<ToolGroups>;
	/** Pass Claude Code `--settings` turning its wheel acceleration off
	 *  (#569). Default false — it outranks the user's own Claude
	 *  settings, so Skein only does it when asked. */
	disableClaudeWheelAcceleration: boolean;
	lowerHarnessPriority: boolean;
	/** Context size in tokens above which a harness is marked (#368).
	 *  `null`/absent = off. */
	contextThreshold?: number | null;
	/** The daemon's context-limit nudge (#689). Absent = `{ enabled: true,
	 *  body: null }`; a null body is the default text. */
	contextNudge?: { enabled: boolean; body: string | null };
	/** Per-agent context limits (#843); first matching pattern wins, no match
	 *  uses `contextThreshold`. Absent = none. */
	contextLimits?: ContextLimitRule[] | null;
	/** Whether landing work needs the reviewer's sign-off, unless a project
	 *  says otherwise. Absent (an older daemon) = true. */
	signoffRequired?: boolean;
	/** Keyed by `signoffProjectKeys`. Absent = none. */
	projects?: Record<string, ProjectSettings>;
}

export interface SpawnSettingsPayload {
	settings: SpawnSettings;
	/** Set when the settings file exists but couldn't be used. */
	degraded: string | null;
	settingsPath: string;
}

export type PathSource = "added" | "shell" | "inherited";

export interface PathEntryReport {
	entry: string;
	exists: boolean;
	source: PathSource;
}

export interface ProbeReport {
	state:
		| "pending"
		| "captured"
		| "disabled"
		| "not_applicable"
		| "unsupported_shell"
		| "timeout"
		| "spawn_failed"
		| "no_payload";
	shell: string;
	elapsedMs: number;
	argv: string[];
	message: string | null;
	/** True only when the shell's whole environment was captured, not just PATH. */
	envCaptured: boolean;
}

export interface ProgramReport {
	name: string;
	resolved: string | null;
}

/** Why one of the user's PATH additions didn't make it in. */
export type DropReason = "unresolved" | "not_absolute" | "separator" | "missing" | "duplicate";

export interface DroppedAddition {
	entry: string;
	reason: DropReason;
}

/** The environment a harness would get if it spawned right now. */
export interface EnvPreview {
	shell: string;
	probe: ProbeReport;
	path: PathEntryReport[];
	programs: ProgramReport[];
	stripped: string[];
	/** Names only, never values: variables inherited from the login shell. */
	loginEnvKeys: string[];
	extraEnvKeys: string[];
	/** Additions that were skipped, with the reason. */
	droppedAdditions: DroppedAddition[];
	/** Extra-env keys Skein owns and therefore refused. */
	ignoredEnvKeys: string[];
	/** Set when a shell is configured but isn't a runnable file. */
	shellRejected: string | null;
	launchContext: "bundled" | "terminal";
	/** Active env profile (#615); names only, never values. Absent on older backends. */
	envProfile?: string | null;
	profileSetKeys?: string[];
	profileUnsetKeys?: string[];
}

/** What Skein injects so an agent CLI can reach the review API, and
 *  where the shipped bundle resolved to (#215). Both mechanisms are
 *  additive — they never replace the user's own plugins or config —
 *  but the panel shows them anyway, with a switch. */
export interface HarnessConfigStatus {
	/** Absolute path to the Claude Code plugin directory, or `null`
	 *  when the bundle didn't resolve. */
	claudePlugin: string | null;
	opencodeConfig: string | null;
	/** Why either is missing. */
	error: string | null;
	/** The flag Skein appends, so the panel shows the argument itself
	 *  rather than describing it. */
	claudeFlag: string;
	/** The variable set for a Claude harness's post-exit shell (#318). */
	claudeShellVar: string;
	opencodeVar: string;
	/** Skein's own Hermes profile (#626). */
	hermesProfile: string;
	/** The Hermes root the profile lives under; `null` when unresolved. */
	hermesRoot: string | null;
}

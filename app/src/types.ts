// Domain types.
//
// A Room is a top-level tab — repo + branch + task + cwd. A Room owns
// N Harnesses; every harness in a Room shares the same worktree. The
// agent tool's own conversation id (Claude / opencode) lives on the
// Harness as `sessionId`, which is the only meaning of "session" in
// Skein's vocabulary now.

// The types live in harnessTypes.ts (Harness and sub-types), roomTypes.ts
// (Room) and spawnEnvTypes.ts (spawn environment); this file re-exports them
// so every importer keeps working.
export type {
	Harness,
	HarnessKind,
	LaunchMode,
	OpencodeVersion,
	RemoteSpec,
	ShellClaim,
	Status,
	WireHarness,
} from "./harnessTypes.ts";
export type { RepoIdentity, Room, WireRoom } from "./roomTypes.ts";
export type {
	CaptureMode,
	DroppedAddition,
	DropReason,
	EnvPreview,
	EnvProfile,
	EnvProfileVar,
	EnvVar,
	HarnessConfigStatus,
	PathEntryReport,
	PathSource,
	ProbeReport,
	ProgramReport,
	ProjectSettings,
	SpawnSettings,
	SpawnSettingsPayload,
	ToolGroups,
} from "./spawnEnvTypes.ts";

export type Theme = "dark" | "light";
export type Density = "compact" | "regular" | "comfy";

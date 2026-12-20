// localStorage-backed app preferences.
//
// These are app-wide, not per-room: theme, density, font size, split
// sizes. We keep them out of sqlite because Rust never reads them and
// the WebView's localStorage already lives in the app data dir.

import { type Dispatch, type SetStateAction, useEffect, useState } from "react";

import { DEFAULT_BRANCH_TEMPLATE } from "./branchName.ts";
import { DEFAULT_VERSION_NOTICE_MODE, type VersionNoticeMode } from "./claudeVersion.ts";
import { type CustomNudge, parseCustomNudges, serializeCustomNudges } from "./customNudges.ts";
import { parseRoomKey, type RoomKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import type { NudgeOverrides } from "./nudgeRegistry.ts";
import type { HarnessKind } from "./types";

const KEY_PREFIX = "skein:";

export const usePersistedState = <T>(key: string, initial: T): [T, Dispatch<SetStateAction<T>>] => {
	const fullKey = KEY_PREFIX + key;
	const [value, setValue] = useState<T>(() => {
		try {
			const raw = localStorage.getItem(fullKey);
			if (raw === null) return initial;
			return JSON.parse(raw) as T;
		} catch {
			// Corrupted blob (most likely a shape change between versions).
			// Fall back to the default rather than crashing the app.
			return initial;
		}
	});
	useEffect(() => {
		localStorage.setItem(fullKey, JSON.stringify(value));
	}, [fullKey, value]);
	return [value, setValue];
};

// ── System-wide Control Center shortcut (#559) ─────────────────────
//
// On by default: an absent key means enabled (`usePersistedState` falls
// back to this), so only an explicit opt-out is ever stored.
export const GLOBAL_CC_SHORTCUT_KEY = "globalCcShortcut";
export const GLOBAL_CC_SHORTCUT_DEFAULT = true;

// ── Stop the daemon on quit (#800) ──────────────────────────────────
//
// A client setting, off by default: a plain quit leaves the daemon and its
// harnesses running. The quit path reads it straight from storage.
export const STOP_DAEMON_ON_QUIT_KEY = "stopDaemonOnQuit";

export const getStopDaemonOnQuit = (): boolean => {
	try {
		return localStorage.getItem(KEY_PREFIX + STOP_DAEMON_ON_QUIT_KEY) === "true";
	} catch {
		return false;
	}
};

// ── New Room memory (#226, #231) ───────────────────────────────────
//
// The New Room dialog used to start blank every time, so the third room
// of the day in the same place cost exactly as much as the first. This
// is the whole memory: the last folder successfully submitted, plus
// per-folder defaults, so somewhere you always branch from `main` with
// Claude opens that way.
//
// Keyed on **folders, not repos** (#231). A repo contributes its root
// (worktrees resolve to the main checkout first, so every room in a
// repo shares one entry); a plain folder contributes itself. Only the
// git fields differ — `baseBranch` is `""` for a non-repo and
// `branchMode` is meaningless there, while `harness` is worth carrying
// forward for any folder at all. Treating repos as the only thing worth
// remembering made a non-git room prefill either nothing or, once the
// memory had seen one repo, an unrelated one.
//
// Deliberately localStorage and not sqlite: Rust never reads it, and a
// wiped blob costs one Browse…, not data. The per-room durable fact
// ("which repo did this room come from") is a different question and
// belongs on `Room` — see #164.

export interface FolderDefaults {
	/** Empty for a folder that is not a git repo. */
	baseBranch: string;
	harness: HarnessKind;
	/** The agent the starting harness was created with (#247), or
	 *  absent for "the tool's own default" — which is also what every
	 *  entry written before this field means, so absent has to keep
	 *  meaning that rather than becoming a gap to fill in.
	 *
	 *  Remembered for the same reason `harness` is: the starting harness
	 *  of the next room in this folder is nearly always the last one,
	 *  and an agent is now half of what that harness *is*. Not keyed by
	 *  kind — one folder, one starting harness, one agent; the per-kind
	 *  default is #248's, and it belongs in Settings, not here. */
	agent?: string;
	/** #627: the Hermes profile the starting harness was created with. Only
	 *  meaningful when `harness` is hermes; absent reads as Skein's own. */
	hermesProfile?: string;
	/** The worktree branch template this folder last submitted with
	 *  (#227), e.g. `feat/{slug}` — absent for "use the app-wide
	 *  template", which is also what every entry written before this
	 *  field means. See `branchTemplateFor`. */
	branchTemplate?: string;
	/** Meaningless for a non-repo folder; kept so repos round-trip cleanly. */
	branchMode: "worktree" | "current";
	/** Epoch ms. Only used for MRU ordering, which has no UI yet. */
	lastUsed: number;
}

export interface NewRoomMemory {
	/** Last folder successfully submitted, or null on a fresh install. */
	last: string | null;
	folders: Record<string, FolderDefaults>;
	/** #990: remembered choices of each REMOTE daemon, by daemon id. The
	 *  top-level fields stay the local daemon's, so old values need no
	 *  migration. Read and written only through `newRoomHosts/scopedMemory`. */
	hosts?: Record<string, { last: string | null; folders: Record<string, FolderDefaults> }>;
}

export const EMPTY_NEW_ROOM_MEMORY: NewRoomMemory = { last: null, folders: {} };

/**
 * The stored `folders` map, or an empty one.
 *
 * `usePersistedState` recovers from an unparseable blob but not from a
 * shape that parsed into the wrong thing, and this key has already held
 * a `{ last, repos }` shape during #226's review. Reading through this
 * means an older blob degrades to "no memory yet" instead of throwing
 * on `Object.entries(undefined)`.
 */
const foldersOf = (memory: NewRoomMemory): Record<string, FolderDefaults> => memory.folders ?? {};

/** Per-folder defaults, or undefined for a folder we have not seen. */
export const defaultsFor = (memory: NewRoomMemory, folder: string): FolderDefaults | undefined =>
	folder ? foldersOf(memory)[folder] : undefined;

/**
 * Fold a successful room creation into the memory.
 *
 * Called only after the room is actually created — never on open or on
 * typing. A create that failed must not teach the dialog anything, or
 * one bad path poisons every subsequent open.
 */
export const rememberFolder = (
	memory: NewRoomMemory,
	folder: string,
	defaults: Omit<FolderDefaults, "lastUsed">,
): NewRoomMemory => ({
	last: folder,
	folders: {
		...foldersOf(memory),
		[folder]: { ...defaults, lastUsed: Date.now() },
	},
});

// ── Default agent per kind (#248) ──────────────────────────────────
//
// Owned by the daemon's settings.json since #730 (`defaultAgentsStore.ts`
// loads and writes it); the old localStorage key is only a one-time
// import source and is never the authority again.
//
// A kind with no entry has no default, which means "let the tool's own
// `agent` setting decide" — the same thing an absent `Harness.agent`
// means. That state is the absence of a key, never a name, so there is
// no string a user could pick that collapses into it.

export type DefaultAgents = Partial<Record<HarnessKind, string>>;

/** The default agent for `kind`, or undefined for "no default". Also
 *  undefined for a kind that takes no `--agent` at all, so a stale entry
 *  can never ride into a shell's argv. Tolerates a blob that parsed into
 *  the wrong shape, like `foldersOf` does. */
export const defaultAgentFor = (defaults: DefaultAgents, kind: HarnessKind): string | undefined => {
	if (!HARNESS_KINDS[kind].capabilities.agents) return undefined;
	if (typeof defaults !== "object" || defaults === null) return undefined;
	const name = defaults[kind];
	return typeof name === "string" && name.trim() ? name : undefined;
};

// ── Claude Code update notice mode per kind (#491) ─────────────────
//
// Only Claude has a version to compare; every other kind is always off.
// Absent key = the default, never a stored "off".

export type VersionNoticeModes = Partial<Record<HarnessKind, VersionNoticeMode>>;

const isMode = (m: unknown): m is VersionNoticeMode => m === "off" || m === "badge" || m === "auto";

/** The notice mode for `kind`. Tolerates a blob of the wrong shape. */
export const versionNoticeModeFor = (
	modes: VersionNoticeModes,
	kind: HarnessKind,
): VersionNoticeMode => {
	if (kind !== "claude") return "off";
	if (typeof modes !== "object" || modes === null) return DEFAULT_VERSION_NOTICE_MODE;
	const stored = modes[kind];
	return isMode(stored) ? stored : DEFAULT_VERSION_NOTICE_MODE;
};

/** `modes` with `kind` set to `mode`. */
export const withVersionNoticeMode = (
	modes: VersionNoticeModes,
	kind: HarnessKind,
	mode: VersionNoticeMode,
): VersionNoticeModes => ({
	...(typeof modes === "object" && modes !== null ? modes : {}),
	[kind]: mode,
});

/** The agent New Room starts `kind` with in a folder it remembers.
 *
 *  The folder's own memory wins, because it is the more specific fact:
 *  "rooms here start as `reviewer`" beats "Claude usually runs as
 *  `coder`". But only when it names an agent *for this kind* — the
 *  memory holds one starting harness, and its agent means nothing to a
 *  different kind. An entry with no agent falls through to the kind's
 *  default: absent is also what every entry written before #247 says,
 *  so it cannot be read as a deliberate "no agent". */
export const startingAgent = (
	folder: FolderDefaults | undefined,
	kind: HarnessKind,
	defaults: DefaultAgents,
): string | undefined =>
	folder?.harness === kind && folder.agent ? folder.agent : defaultAgentFor(defaults, kind);

/** The Hermes profile New Room starts with in a folder: its remembered one
 *  when the remembered harness is hermes, else Skein's own (#627). Same
 *  shape as `startingAgent`, with no per-kind Settings layer. */
export const startingHermesProfile = (folder: FolderDefaults | undefined): string =>
	folder?.harness === "hermes" && folder.hermesProfile ? folder.hermesProfile : "skein";

// ── Branch template per folder (#227) ──────────────────────────────
//
// Mirrors `startingAgent`'s fallback chain, one level simpler: there is
// no per-kind layer here, just folder → app-wide → the hardcoded
// default, because a branch template isn't scoped to a harness kind.

/** The worktree branch template New Room proposes for `folder`: its own
 *  remembered template, else the app-wide one, else
 *  `DEFAULT_BRANCH_TEMPLATE`. The app-wide fallback is `??`, not `||`:
 *  a deliberately blank Settings template means "just the slug"
 *  (`applyBranchTemplate("")`), not "fall through to `skein/{slug}`" —
 *  only an *absent* app template (nothing set yet) reads as that. */
export const branchTemplateFor = (
	memory: NewRoomMemory,
	folder: string,
	appTemplate: string | undefined,
): string =>
	defaultsFor(memory, folder)?.branchTemplate || (appTemplate ?? DEFAULT_BRANCH_TEMPLATE);

export interface RecentFolder {
	folder: string;
	defaults: FolderDefaults;
}

/**
 * Known folders, most recently used first, capped at `limit` (#233).
 *
 * The cap is what keeps the list honest without a prune step: folders
 * are never validated here — checking each one would be a round-trip
 * per row for a list that is usually only glanced at — so a folder that
 * has since been deleted stays in the memory until enough newer ones
 * push it off the end. Picking a dead one is caught by the dialog's
 * `missing` status, which is the same check every other path goes
 * through.
 */
export const recentFolders = (memory: NewRoomMemory, limit = 8): RecentFolder[] =>
	Object.entries(foldersOf(memory))
		.sort(([, a], [, b]) => b.lastUsed - a.lastUsed)
		.slice(0, limit)
		.map(([folder, defaults]) => ({ folder, defaults }));

// ── Nudge body overrides (#355) ─────────────────────────────────────
//
// localStorage and not sqlite, same reasoning as `DefaultAgents` above:
// the frontend builds the pasted prompt (`review/nudges.ts`), Rust never
// reads it. One key holds the whole override map rather than one key
// per nudge id, so adding a nudge in `nudgeRegistry.ts` never touches
// this file.

const NUDGE_OVERRIDES_KEY = `${KEY_PREFIX}nudgeBodies`;

/**
 * The stored nudge-body overrides, or `{}`.
 *
 * Tolerant of a missing key, unparseable JSON, JSON that parsed into
 * something other than an object, and a value that parsed into an
 * object but holds non-string entries (an id whose value isn't a
 * string, e.g. from a shape change) — each of those degrades to "no
 * override for that id" rather than throwing, the same recovery
 * `usePersistedState` gives every other pref.
 */
export const loadNudgeOverrides = (): NudgeOverrides => {
	try {
		const raw = localStorage.getItem(NUDGE_OVERRIDES_KEY);
		if (raw === null) return {};
		const parsed: unknown = JSON.parse(raw);
		if (typeof parsed !== "object" || parsed === null) return {};
		const out: Record<string, string> = {};
		for (const [id, body] of Object.entries(parsed as Record<string, unknown>)) {
			if (typeof body === "string") out[id] = body;
		}
		return out;
	} catch {
		return {};
	}
};

/** Persist `overrides` wholesale — the same "load once, save the whole
 *  map" shape every other pref here uses. */
export const saveNudgeOverrides = (overrides: NudgeOverrides): void => {
	localStorage.setItem(NUDGE_OVERRIDES_KEY, JSON.stringify(overrides));
};

// ── Custom nudges (#883) ────────────────────────────────────────────
//
// User-written nudges, kept apart from the body overrides above: those
// edit a built-in's text, these are whole nudges. One versioned envelope
// under one key; `customNudges.ts` owns the shape and the tolerance.

const CUSTOM_NUDGES_KEY = `${KEY_PREFIX}customNudges`;

/** The stored custom nudges, or `[]` for a missing key or unusable JSON. */
export const loadCustomNudges = (): CustomNudge[] => {
	try {
		const raw = localStorage.getItem(CUSTOM_NUDGES_KEY);
		if (raw === null) return [];
		return parseCustomNudges(JSON.parse(raw));
	} catch {
		return [];
	}
};

/** Persist the whole list, wrapped in its versioned envelope. */
export const saveCustomNudges = (list: CustomNudge[]): void => {
	localStorage.setItem(CUSTOM_NUDGES_KEY, JSON.stringify(serializeCustomNudges(list)));
};

// #568: the host and tool last used in the picker's remote step.
const REMOTE_LAST_KEY = `${KEY_PREFIX}remoteLast`;

export const loadRemoteLast = (): { host: string; tool: string } => {
	try {
		const parsed: unknown = JSON.parse(localStorage.getItem(REMOTE_LAST_KEY) ?? "null");
		const p = (typeof parsed === "object" && parsed !== null ? parsed : {}) as Record<
			string,
			unknown
		>;
		return {
			host: typeof p.host === "string" ? p.host : "",
			tool: typeof p.tool === "string" && p.tool ? p.tool : "claude",
		};
	} catch {
		return { host: "", tool: "claude" };
	}
};

export const saveRemoteLast = (last: { host: string; tool: string }): void => {
	localStorage.setItem(REMOTE_LAST_KEY, JSON.stringify(last));
};

// #767: the room that was active when Skein was last used, a room key
// (#986). The value is untrusted: anything that is not `<daemon>/<id>` reads
// as none (a bare id from before #986 is rewritten by prefsKeyMigration).
export const LAST_ACTIVE_ROOM_KEY = `${KEY_PREFIX}lastActiveRoom`;

export const loadLastActiveRoom = (): RoomKey | null => {
	try {
		const raw = localStorage.getItem(LAST_ACTIVE_ROOM_KEY);
		return raw ? parseRoomKey(raw) : null;
	} catch {
		return null;
	}
};

export const saveLastActiveRoom = (room: RoomKey): void => {
	try {
		localStorage.setItem(LAST_ACTIVE_ROOM_KEY, room);
	} catch {
		// Best effort: a full or blocked store just means no memory.
	}
};

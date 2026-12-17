import type { DaemonId, RoomKey } from "./daemonKeys.ts";
import type { Harness, Status, WireHarness } from "./harnessTypes.ts";
import type { Todo } from "./todos/model.ts";

// The Room record. Re-exported from ./types.ts.

/** The room as the daemon sends it and as commands send it back: no key (#986). */
export interface WireRoom {
	id: string;
	name: string;
	task: string;
	status: Status;
	badge: number;
	harnesses: WireHarness[];
	activeHarnessId: string;
	// Daemon-owned per-room revision (#756): bumped by the daemon on every change, never written by the client.
	revision?: number;
	cwd?: string;
	// Branch and repo display label are present only for git-backed
	// rooms (chapter 6 phase 3). When `branch` is set the room renders
	// a LiveStatus pane and the tab subtext shows `repo · branch`;
	// when absent the cwd is treated as a plain folder.
	branch?: string;
	repo?: string;
	// Close timestamp (epoch ms). Absent = active (rendered as a tab).
	// Present = archived (hidden from the tab strip but listed in the
	// reopen modal). Chapter 6 phase 2.
	archived?: number;
	// #417: epoch ms when an archived room was retired; only meaningful
	// with `archived`. Retired = history: hidden from Reopen by default,
	// never matched by path, and it keeps its sessions row so the #237
	// sweep never erases its history.
	retired?: number;
	// Canonical main-checkout path of the git repo this room belongs to
	// (resolved from a worktree via skein-git `main_repo_root()`).
	// Absent for non-git rooms and rooms not yet resolved. This is the
	// room-group key (#76), and is kept even if the folder later
	// disappears (#164).
	repoRoot?: string;
	// #418: which repo this room belongs to. Root commits are stable across
	// renames, remotes and clones; `originUrl` is display only. Backfilled
	// on hydrate for rooms that predate it.
	repoIdentity?: RepoIdentity;
	// #842: the daemon's verdict on an open room's folder: why its harnesses are
	// not started. Daemon-owned (never sent); absent = not gated.
	gate?: RoomGate;
	// #328: set when a room is created without switching to it
	// (`createRoom(args, { activate: false })`), cleared the moment it
	// becomes the active room. A ROOM-level mark rather than a
	// harness-level `pendingNotifications` bump: a freshly created room
	// has no harness activity yet (nothing has run, so nothing would
	// naturally badge it), and the thing the user hasn't looked at is
	// the room's existence itself, not any one harness inside it.
	attention?: true;
	// #330: which room + harness asked for this one via the `create_room`
	// agent verb. Absent for every room created through the New Room
	// dialog. `#[serde(default)]` on the Rust side per the post-v0.2.5
	// field policy — an old blob has no opinion here.
	// #356: `promptFirstLine` and `baseSha` are what `list_rooms` needs
	// for a director rebuilding its room table after compaction — a
	// title for a room with no `name` of its own, and the commit the
	// worktree was cut from. Both optional: `promptFirstLine` is unset
	// when `create_room` was given no `prompt`; `baseSha` is unset for
	// `branchMode: "current"` (no new worktree is cut, so there is no
	// "base" to report) or when reading it failed.
	createdBy?: {
		roomId: string;
		harnessId: string;
		promptFirstLine?: string;
		baseSha?: string;
	};
	// #411: set when the `close_room` agent verb archived this room
	// (never for a human close, which needs no attribution — the user
	// is looking at the tab they just clicked). `harnessId` is absent
	// when the caller's `X-Skein-Harness` header was empty, same as
	// `createdBy` handles it. Cleared on unarchive: a reopened room was
	// never "closed by" anyone any more, and `closedBy` surviving a
	// reopen would misattribute whatever happens after.
	closedBy?: {
		roomId: string;
		harnessId?: string;
		at: number;
	};
	// #335: the room's manual todo list. Rust round-trips each entry
	// opaquely (`todos: Option<Vec<Value>>`); the shape lives in
	// `todos/model.ts`.
	todos?: Todo[];
}

/** The client room (#986): the wire room plus the daemon-qualified key. `id` stays the bare wire id. */
export interface Room extends Omit<WireRoom, "harnesses"> {
	key: RoomKey;
	daemon: DaemonId;
	harnesses: Harness[];
}

/** #842: why the daemon gates an open room (mirrors `RoomGate`). */
export type RoomGate = "missingFolder" | "repoMismatch";

/** #418: mirrors `git_repo_identity` (minus the null-vs-absent originUrl). */
export interface RepoIdentity {
	rootCommits: string[];
	originUrl?: string;
}

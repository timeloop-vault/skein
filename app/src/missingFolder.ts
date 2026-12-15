// Issue #164: a room whose folder (`Room.cwd`) no longer exists must
// never silently run its harnesses somewhere else. Pure logic lives
// here — App.tsx owns the runtime `missingFolders` set (detection is
// async, via `git_inspect_folder`, and deliberately not a `Room`
// field: it is a fact about the filesystem right now, not something
// to persist) and MissingFolderCard.tsx owns the chrome.

import { HARNESS_KINDS } from "./data.tsx";
import type { Room } from "./types.ts";

/** The slice of `FolderInfoDto` (git.rs / App.tsx) that `recoveryOptions`
 *  needs about the room's `repoRoot` — never about the missing
 *  `room.cwd` itself, which is a different folder. */
export interface RepoRootInfo {
	exists: boolean;
	isRepo: boolean;
	branches: { name: string }[];
}

export type RecoveryOptions =
	| { canRecreateWorktree: true }
	| { canRecreateWorktree: false; reason: string };

/** Whether "Recreate worktree" should be offered for a room whose
 *  folder is missing, and why not when it can't be. Never offered
 *  speculatively: `git_restore_worktree` re-attaches an *existing*
 *  branch at the room's old path, so it only makes sense when the
 *  room really was a worktree (its cwd differs from its repoRoot),
 *  the repo it came from is still there, and the branch is still in
 *  it. `repoInfo` undefined means "not checked yet" — same as any
 *  other reason not to offer it. */
export function recoveryOptions(room: Room, repoInfo: RepoRootInfo | undefined): RecoveryOptions {
	if (!room.branch) {
		return { canRecreateWorktree: false, reason: "This room has no branch on record." };
	}
	if (!room.repoRoot) {
		return { canRecreateWorktree: false, reason: "This room's repository isn't known." };
	}
	if (room.cwd === room.repoRoot) {
		return {
			canRecreateWorktree: false,
			reason: "This room is the main checkout, not a worktree.",
		};
	}
	if (!repoInfo) {
		return { canRecreateWorktree: false, reason: "Checking the repository…" };
	}
	if (!repoInfo.exists) {
		return {
			canRecreateWorktree: false,
			reason: `The repository at ${room.repoRoot} is also missing.`,
		};
	}
	if (!repoInfo.isRepo) {
		return {
			canRecreateWorktree: false,
			reason: `${room.repoRoot} is no longer a git repository.`,
		};
	}
	if (!repoInfo.branches.some((b) => b.name === room.branch)) {
		return {
			canRecreateWorktree: false,
			reason: `Branch "${room.branch}" no longer exists in the repository.`,
		};
	}
	return { canRecreateWorktree: true };
}

/** The harnesses of `room` whose conversation must be dropped when the room
 *  moves to another folder (#164, #758). Every harness whose `cwd` is set
 *  and equals the room's old `cwd` moves with it (the daemon's `repointRoom`
 *  rule). A resumed conversation is keyed to the OLD folder (Claude's own
 *  store is keyed by cwd), so a moved harness that has a `cmd` and can resume
 *  (`capabilities.resume`) must not resume into the new one. The caller
 *  clears each id through `reportHarnessSession` (mode "clear", awaited)
 *  BEFORE sending the repoint. A harness that can't resume anyway (copilot,
 *  a shell) just moves. */
export function sessionsToClearOnRepoint(room: Room): string[] {
	return room.harnesses
		.filter(
			(h) => h.cwd && h.cwd === room.cwd && h.cmd && HARNESS_KINDS[h.kind].capabilities.resume,
		)
		.map((h) => h.id);
}

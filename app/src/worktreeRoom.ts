import { invoke } from "@tauri-apps/api/core";
import {
	applyBranchTemplate,
	branchFieldProblem,
	taskSlug,
	templateFromBranch,
	worktreeLeaf,
} from "./branchName.ts";
import type { DaemonId } from "./daemonKeys.ts";
import type { CreateRoomArgs, FolderInfoDto } from "./NewRoomDialogTypes.ts";
import type { HarnessKind } from "./types.ts";

// One place that turns "folder + task + harness + branch choice" into a
// `CreateRoomArgs` (#328), creating the worktree when asked. Split out of
// `useNewRoomForm.tsx`'s `submit()` so the New Room dialog and the future
// agent-API room-creation handler (#330) share one set of rules instead of
// two copies that can drift. Planning is separate from the worktree write
// (#449): validation answers at once, `git worktree add` can take long.

/** What `git worktree add` needs. */
export interface WorktreeRequest {
	repoPath: string;
	branch: string;
	baseBranch: string;
	worktreePath: string;
}

/** The git-backed operations this needs, injected so tests don't spawn a
 *  real `invoke`. `worktreeGitFor` below is the real implementation,
 *  wired to the exact Tauri commands / arg keys the dialog used inline. */
export interface WorktreeGit {
	inspectFolder(path: string): Promise<FolderInfoDto>;
	proposeWorktreePath(repoPath: string, leaf: string): Promise<string>;
	addWorktree(args: WorktreeRequest): Promise<{ name: string; path: string }>;
}

/** The real implementation for one daemon (#990): every call names it, so a
 *  remote target never reads or writes the local disk. No daemon = local. */
export const worktreeGitFor = (daemon?: DaemonId | null): WorktreeGit => {
	const to = daemon ? { daemon } : {};
	return {
		inspectFolder: (path) => invoke<FolderInfoDto>("git_inspect_folder", { path, ...to }),
		proposeWorktreePath: (repoPath, leaf) =>
			invoke<string>("git_propose_worktree_path", { repoPath, taskSlug: leaf, ...to }),
		addWorktree: ({ repoPath, branch, baseBranch, worktreePath }) =>
			invoke<{ name: string; path: string }>("git_add_worktree", {
				repoPath,
				branch,
				baseBranch,
				worktreePath,
				...to,
			}),
	};
};

/** Whether the requested worktree already stands on its branch (#449): a
 *  retry after a lost reply must not add it again. */
export const worktreeReadyProbe =
	(git: Pick<WorktreeGit, "inspectFolder">, { worktreePath, branch }: WorktreeRequest) =>
	async (): Promise<boolean> => {
		const info = await git.inspectFolder(worktreePath);
		return info.exists && info.isRepo && info.pickedHead === branch;
	};

export interface CreateRoomSpec {
	folder: string;
	task: string;
	harness: HarnessKind;
	/** The agent the starting harness spawns as (#247), or absent for the
	 *  tool's own default. */
	agent?: string;
	/** #627: Hermes profile for the starting harness, when it is hermes. */
	hermesProfile?: string;
	branchMode: "worktree" | "current";
	/** Worktree mode only. Omitted → `branchTemplate` applied to the task
	 *  slug. Current mode ignores this — the branch is always the repo's
	 *  own HEAD, exactly as the dialog does today. */
	branch?: string;
	/** Omitted → the repo's HEAD, falling back to its first branch, falling
	 *  back to "" for a folder with no branches at all. */
	baseBranch?: string;
	/** The template a blank `branch` fills in via `applyBranchTemplate`. */
	branchTemplate: string;
}

/** What the caller should remember about a successful create — mirrors
 *  the `remember()` closure `submit()` used to run inline. */
export interface CreateRoomRemember {
	baseBranch: string;
	branchTemplate?: string;
}

export type CreateRoomOutcome =
	| {
			ok: true;
			args: CreateRoomArgs;
			remember: CreateRoomRemember;
			/** Worktree mode only, and only when the chosen `baseBranch` is a
			 *  LOCAL branch that is behind its upstream (#367) — a remote-tracking
			 *  base (e.g. "origin/main") is read fresh from the ref itself, so
			 *  there's nothing to warn about. A lower bound: Skein never fetches,
			 *  so this is only as fresh as the last fetch. */
			baseBehindUpstream?: number;
	  }
	| { ok: false; error: string };

export type RoomPlan =
	| { ok: false; error: string }
	/** Nothing slow left to do: `args` can be committed as they are. */
	| { ok: true; kind: "ready"; args: CreateRoomArgs; remember: CreateRoomRemember }
	| {
			ok: true;
			kind: "worktree";
			worktree: WorktreeRequest;
			/** `cwd` is the PROPOSED worktree path; the path `addWorktree`
			 *  answers replaces it. */
			args: CreateRoomArgs;
			remember: CreateRoomRemember;
			/** As on `CreateRoomOutcome`. */
			baseBehindUpstream?: number;
	  };

export type WorktreeRoomPlan = Extract<RoomPlan, { kind: "worktree" }>;

/**
 * Validate `spec` and say what creating the room takes, writing nothing
 * (#449).
 *
 * Validation failures (empty task, missing folder, a repo-only mode on a
 * non-repo folder, a bad/colliding branch name, a worktree folder already
 * sitting at the proposed path, an unknown base branch) come back as
 * `{ ok: false, error }` — no throw. A failure from an underlying git call
 * itself (a network hiccup) propagates as a thrown error.
 *
 * `spec.baseBranch` may name either a local branch (`info.branches`) or a
 * remote-tracking ref (`info.remoteBranches`, e.g. "origin/main") — #367.
 * `git_add_worktree` prefers a local branch of the same name if both exist.
 */
export async function planRoom(
	spec: CreateRoomSpec,
	git: WorktreeGit = worktreeGitFor(),
): Promise<RoomPlan> {
	const task = spec.task.trim();
	if (!task) return { ok: false, error: "task can't be empty" };

	const info = await git.inspectFolder(spec.folder);
	if (!info.exists) return { ok: false, error: "folder not found" };

	if (!info.isRepo) {
		if (spec.branchMode === "worktree") {
			return { ok: false, error: "not a git repo" };
		}
		// Non-git folder, "current" mode: a plain folder room, no branch —
		// exactly what the dialog has always done for a non-repo folder.
		return {
			ok: true,
			kind: "ready",
			args: {
				cwd: spec.folder,
				task,
				harness: spec.harness,
				...(spec.agent ? { agent: spec.agent } : {}),
				...(spec.hermesProfile ? { hermesProfile: spec.hermesProfile } : {}),
			},
			remember: { baseBranch: "" },
		};
	}

	const repoRoot = info.root;
	const defaultBaseBranch = info.head || info.branches[0]?.name || "";

	if (spec.branchMode === "current") {
		const baseBranch = spec.baseBranch ?? defaultBaseBranch;
		return {
			ok: true,
			kind: "ready",
			args: {
				cwd: spec.folder,
				task,
				harness: spec.harness,
				...(spec.agent ? { agent: spec.agent } : {}),
				...(spec.hermesProfile ? { hermesProfile: spec.hermesProfile } : {}),
				branch: info.pickedHead ?? "HEAD",
				repoRoot,
			},
			remember: { baseBranch },
		};
	}

	// Worktree mode.
	const branch = spec.branch?.trim() || applyBranchTemplate(spec.branchTemplate, taskSlug(task));
	const baseBranch = spec.baseBranch ?? defaultBaseBranch;
	if (!baseBranch) return { ok: false, error: "no base branch available" };
	if (
		spec.baseBranch &&
		!info.branches.some((b) => b.name === spec.baseBranch) &&
		!info.remoteBranches.includes(spec.baseBranch)
	) {
		return { ok: false, error: "unknown base branch" };
	}

	const worktreePath = await git.proposeWorktreePath(repoRoot, worktreeLeaf(branch));
	const worktreeInfo = await git.inspectFolder(worktreePath);
	const problem = branchFieldProblem(
		branch,
		info.branches.map((b) => b.name),
		worktreeInfo.exists,
	);
	if (problem) return { ok: false, error: problem };

	// Only a LOCAL base branch has a `behindUpstream` to report — a
	// remote-tracking base is the upstream (#367).
	const baseLocalBranch = info.branches.find((b) => b.name === baseBranch);
	const baseBehindUpstream =
		baseLocalBranch?.behindUpstream && baseLocalBranch.behindUpstream > 0
			? baseLocalBranch.behindUpstream
			: undefined;

	return {
		ok: true,
		kind: "worktree",
		worktree: { repoPath: repoRoot, branch, baseBranch, worktreePath },
		args: {
			cwd: worktreePath,
			task,
			harness: spec.harness,
			...(spec.agent ? { agent: spec.agent } : {}),
			...(spec.hermesProfile ? { hermesProfile: spec.hermesProfile } : {}),
			branch,
			repoRoot,
		},
		remember: { baseBranch, branchTemplate: templateFromBranch(branch) },
		...(baseBehindUpstream !== undefined ? { baseBehindUpstream } : {}),
	};
}

/**
 * `planRoom`, then the worktree write when the plan needs one. A failure of
 * `git_add_worktree` partway propagates as a thrown error.
 */
export async function createRoomArgs(
	spec: CreateRoomSpec,
	git: WorktreeGit = worktreeGitFor(),
): Promise<CreateRoomOutcome> {
	const plan = await planRoom(spec, git);
	if (!plan.ok) return plan;
	if (plan.kind === "ready") return { ok: true, args: plan.args, remember: plan.remember };
	const wt = await git.addWorktree(plan.worktree);
	return {
		ok: true,
		args: { ...plan.args, cwd: wt.path },
		remember: plan.remember,
		...(plan.baseBehindUpstream !== undefined
			? { baseBehindUpstream: plan.baseBehindUpstream }
			: {}),
	};
}

import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { asDaemonId } from "./daemonKeys.ts";
import type { FolderInfoDto } from "./NewRoomDialogTypes.ts";
import {
	type CreateRoomSpec,
	createRoomArgs,
	planRoom,
	type WorktreeGit,
	worktreeGitFor,
	worktreeReadyProbe,
} from "./worktreeRoom.ts";

function folder(opts: Partial<FolderInfoDto> = {}): FolderInfoDto {
	return {
		exists: true,
		isRepo: true,
		root: "/repo",
		resolvedFromWorktree: false,
		branches: [
			{ name: "main", isHead: true },
			{ name: "feat/taken", isHead: false },
		],
		head: "main",
		pickedHead: "main",
		remoteBranches: [],
		...opts,
	};
}

/** A fake `WorktreeGit`: `inspectFolder` answers `folder` for the repo
 *  root and `worktreeExists` for anything else (the proposed worktree
 *  path), `proposeWorktreePath` and `addWorktree` are recorded so tests
 *  can assert what they were called with. */
function fakeGit(
	opts: { folder?: FolderInfoDto; worktreeExists?: boolean; proposedPath?: string } = {},
): WorktreeGit & { addWorktreeCalls: unknown[]; proposeCalls: unknown[] } {
	const info = opts.folder ?? folder();
	const proposedPath = opts.proposedPath ?? "/repo-wt/leaf";
	const addWorktreeCalls: unknown[] = [];
	const proposeCalls: unknown[] = [];
	return {
		addWorktreeCalls,
		proposeCalls,
		inspectFolder: async (path: string) => {
			if (path === proposedPath) {
				return folder({ exists: opts.worktreeExists ?? false, isRepo: false });
			}
			return info;
		},
		proposeWorktreePath: async (repoPath: string, leaf: string) => {
			proposeCalls.push({ repoPath, leaf });
			return proposedPath;
		},
		addWorktree: async (args) => {
			addWorktreeCalls.push(args);
			return { name: args.branch, path: `${proposedPath}` };
		},
	};
}

const baseSpec: CreateRoomSpec = {
	folder: "/repo",
	task: "fix the thing",
	harness: "claude",
	branchMode: "worktree",
	branch: "feat/fix-the-thing",
	baseBranch: "main",
	branchTemplate: "skein/{slug}",
};

describe("createRoomArgs", () => {
	it("rejects an empty task", async () => {
		const outcome = await createRoomArgs({ ...baseSpec, task: "   " }, fakeGit());
		expect(outcome).toEqual({ ok: false, error: "task can't be empty" });
	});

	it("rejects a missing folder", async () => {
		const git = fakeGit({ folder: folder({ exists: false }) });
		const outcome = await createRoomArgs(baseSpec, git);
		expect(outcome).toEqual({ ok: false, error: "folder not found" });
	});

	it("rejects worktree mode on a non-repo folder", async () => {
		const git = fakeGit({ folder: folder({ isRepo: false }) });
		const outcome = await createRoomArgs(baseSpec, git);
		expect(outcome).toEqual({ ok: false, error: "not a git repo" });
	});

	it("treats a non-repo folder in current mode as a plain-folder room", async () => {
		const git = fakeGit({ folder: folder({ isRepo: false }) });
		const outcome = await createRoomArgs({ ...baseSpec, branchMode: "current" }, git);
		expect(outcome).toEqual({
			ok: true,
			args: { cwd: "/repo", task: "fix the thing", harness: "claude" },
			remember: { baseBranch: "" },
		});
	});

	it("records the picked worktree's own branch in current mode", async () => {
		const git = fakeGit({
			folder: folder({ resolvedFromWorktree: true, head: "main", pickedHead: "feat/x" }),
		});
		const outcome = await createRoomArgs({ ...baseSpec, branchMode: "current" }, git);
		expect(outcome.ok && outcome.args.branch).toBe("feat/x");
	});

	it("rejects a colliding branch name", async () => {
		const outcome = await createRoomArgs({ ...baseSpec, branch: "feat/taken" }, fakeGit());
		expect(outcome).toEqual({ ok: false, error: "branch already exists" });
	});

	it("rejects an invalid branch name", async () => {
		const outcome = await createRoomArgs({ ...baseSpec, branch: "-bad" }, fakeGit());
		expect(outcome).toEqual({ ok: false, error: "can't start with -" });
	});

	it("rejects a worktree path that already exists", async () => {
		const git = fakeGit({ worktreeExists: true });
		const outcome = await createRoomArgs(baseSpec, git);
		expect(outcome).toEqual({ ok: false, error: "worktree folder already exists" });
	});

	it("rejects an unknown base branch", async () => {
		const outcome = await createRoomArgs({ ...baseSpec, baseBranch: "nope" }, fakeGit());
		expect(outcome).toEqual({ ok: false, error: "unknown base branch" });
	});

	it("applies the branch template when branch is omitted", async () => {
		const git = fakeGit();
		const { branch: _branch, ...rest } = baseSpec;
		const spec: CreateRoomSpec = rest;
		const outcome = await createRoomArgs(spec, git);
		expect(outcome.ok).toBe(true);
		if (outcome.ok) {
			expect(outcome.args.branch).toBe("skein/fix-the-thing");
		}
	});

	it("creates a worktree on the happy path", async () => {
		const git = fakeGit();
		const outcome = await createRoomArgs(baseSpec, git);
		expect(outcome).toEqual({
			ok: true,
			args: {
				cwd: "/repo-wt/leaf",
				task: "fix the thing",
				harness: "claude",
				branch: "feat/fix-the-thing",
				repoRoot: "/repo",
			},
			remember: { baseBranch: "main", branchTemplate: "feat/{slug}" },
		});
		expect(git.proposeCalls).toEqual([{ repoPath: "/repo", leaf: "fix-the-thing" }]);
		expect(git.addWorktreeCalls).toEqual([
			{
				repoPath: "/repo",
				branch: "feat/fix-the-thing",
				baseBranch: "main",
				worktreePath: "/repo-wt/leaf",
			},
		]);
	});

	it("keeps the picked worktree as cwd in current mode, repoRoot the main checkout", async () => {
		const git = fakeGit({ folder: folder({ resolvedFromWorktree: true }) });
		const outcome = await createRoomArgs(
			{ ...baseSpec, folder: "/repo-wt/x", branchMode: "current" },
			git,
		);
		expect(outcome.ok).toBe(true);
		if (outcome.ok) {
			expect(outcome.args.cwd).toBe("/repo-wt/x");
			expect(outcome.args.repoRoot).toBe("/repo");
		}
	});

	it("keeps the picked worktree as cwd on Windows paths", async () => {
		const git = fakeGit({
			folder: folder({ root: "C:\\repo", resolvedFromWorktree: true }),
		});
		const outcome = await createRoomArgs(
			{ ...baseSpec, folder: "C:\\repo-wt\\x", branchMode: "current" },
			git,
		);
		expect(outcome.ok).toBe(true);
		if (outcome.ok) {
			expect(outcome.args.cwd).toBe("C:\\repo-wt\\x");
			expect(outcome.args.repoRoot).toBe("C:\\repo");
		}
	});

	it("branches a new worktree off the main checkout when a worktree is picked", async () => {
		const git = fakeGit({ folder: folder({ resolvedFromWorktree: true }) });
		const outcome = await createRoomArgs({ ...baseSpec, folder: "/repo-wt/x" }, git);
		expect(outcome.ok).toBe(true);
		expect(git.proposeCalls).toEqual([{ repoPath: "/repo", leaf: "fix-the-thing" }]);
		expect(git.addWorktreeCalls).toEqual([
			{
				repoPath: "/repo",
				branch: "feat/fix-the-thing",
				baseBranch: "main",
				worktreePath: "/repo-wt/leaf",
			},
		]);
	});

	it("passes an agent through when given", async () => {
		const git = fakeGit();
		const outcome = await createRoomArgs({ ...baseSpec, agent: "reviewer" }, git);
		expect(outcome.ok).toBe(true);
		if (outcome.ok) {
			expect(outcome.args.agent).toBe("reviewer");
		}
	});

	it("uses the repo HEAD for current mode, falling back to HEAD", async () => {
		const git = fakeGit();
		const outcome = await createRoomArgs({ ...baseSpec, branchMode: "current" }, git);
		expect(outcome).toEqual({
			ok: true,
			args: {
				cwd: "/repo",
				task: "fix the thing",
				harness: "claude",
				branch: "main",
				repoRoot: "/repo",
			},
			remember: { baseBranch: "main" },
		});

		const gitNoHead = fakeGit({ folder: folder({ head: null, pickedHead: null }) });
		const { baseBranch: _baseBranch, ...restSpec } = baseSpec;
		const noHeadOutcome = await createRoomArgs({ ...restSpec, branchMode: "current" }, gitNoHead);
		expect(noHeadOutcome.ok).toBe(true);
		if (noHeadOutcome.ok) {
			expect(noHeadOutcome.args.branch).toBe("HEAD");
			expect(noHeadOutcome.remember.baseBranch).toBe("main");
		}
	});

	it("accepts a remote-tracking base branch and passes it to addWorktree", async () => {
		const git = fakeGit({
			folder: folder({ remoteBranches: ["origin/main", "origin/release"] }),
		});
		const outcome = await createRoomArgs({ ...baseSpec, baseBranch: "origin/main" }, git);
		expect(outcome.ok).toBe(true);
		expect(git.addWorktreeCalls).toEqual([
			{
				repoPath: "/repo",
				branch: "feat/fix-the-thing",
				baseBranch: "origin/main",
				worktreePath: "/repo-wt/leaf",
			},
		]);
	});

	it("still rejects a base branch that is neither local nor remote-tracking", async () => {
		const git = fakeGit({ folder: folder({ remoteBranches: ["origin/main"] }) });
		const outcome = await createRoomArgs({ ...baseSpec, baseBranch: "origin/nope" }, git);
		expect(outcome).toEqual({ ok: false, error: "unknown base branch" });
	});

	it("reports baseBehindUpstream when the chosen local base is behind", async () => {
		const git = fakeGit({
			folder: folder({
				branches: [
					{ name: "main", isHead: true, behindUpstream: 3 },
					{ name: "feat/taken", isHead: false },
				],
			}),
		});
		const outcome = await createRoomArgs(baseSpec, git);
		expect(outcome.ok).toBe(true);
		if (outcome.ok) {
			expect(outcome.baseBehindUpstream).toBe(3);
		}
	});

	it("omits baseBehindUpstream when the base is up to date or has no upstream", async () => {
		const upToDate = fakeGit({
			folder: folder({
				branches: [
					{ name: "main", isHead: true, behindUpstream: 0 },
					{ name: "feat/taken", isHead: false },
				],
			}),
		});
		const upToDateOutcome = await createRoomArgs(baseSpec, upToDate);
		expect(upToDateOutcome.ok).toBe(true);
		if (upToDateOutcome.ok) {
			expect(upToDateOutcome.baseBehindUpstream).toBeUndefined();
		}

		const noUpstream = fakeGit();
		const noUpstreamOutcome = await createRoomArgs(baseSpec, noUpstream);
		expect(noUpstreamOutcome.ok).toBe(true);
		if (noUpstreamOutcome.ok) {
			expect(noUpstreamOutcome.baseBehindUpstream).toBeUndefined();
		}
	});
});

describe("worktreeGitFor", () => {
	beforeEach(() => invokeMock.mockReset().mockResolvedValue(null));

	it("names the daemon on all three git calls", async () => {
		const daemon = asDaemonId("d-remote");
		const git = worktreeGitFor(daemon);
		await git.inspectFolder("/r");
		await git.proposeWorktreePath("/r", "leaf");
		await git.addWorktree({ repoPath: "/r", branch: "b", baseBranch: "main", worktreePath: "/w" });
		expect(invokeMock.mock.calls).toEqual([
			["git_inspect_folder", { path: "/r", daemon }],
			["git_propose_worktree_path", { repoPath: "/r", taskSlug: "leaf", daemon }],
			[
				"git_add_worktree",
				{ repoPath: "/r", branch: "b", baseBranch: "main", worktreePath: "/w", daemon },
			],
		]);
	});

	it("sends no daemon key without a target", async () => {
		await worktreeGitFor(null).inspectFolder("/r");
		expect(invokeMock).toHaveBeenCalledWith("git_inspect_folder", { path: "/r" });
	});
});

describe("planRoom (#449)", () => {
	it("plans a worktree without adding it", async () => {
		const git = fakeGit({
			folder: folder({
				branches: [{ name: "main", isHead: true, behindUpstream: 2 }],
			}),
		});
		const plan = await planRoom(baseSpec, git);
		expect(git.addWorktreeCalls).toEqual([]);
		expect(plan).toEqual({
			ok: true,
			kind: "worktree",
			worktree: {
				repoPath: "/repo",
				branch: "feat/fix-the-thing",
				baseBranch: "main",
				worktreePath: "/repo-wt/leaf",
			},
			args: {
				cwd: "/repo-wt/leaf",
				task: "fix the thing",
				harness: "claude",
				branch: "feat/fix-the-thing",
				repoRoot: "/repo",
			},
			remember: { baseBranch: "main", branchTemplate: "feat/{slug}" },
			baseBehindUpstream: 2,
		});
	});

	it("is ready at once in current mode and for a non-repo folder", async () => {
		const current = await planRoom({ ...baseSpec, branchMode: "current" }, fakeGit());
		expect(current.ok && current.kind).toBe("ready");
		const plain = await planRoom(
			{ ...baseSpec, branchMode: "current" },
			fakeGit({ folder: folder({ isRepo: false }) }),
		);
		expect(plain.ok && plain.kind).toBe("ready");
	});

	it("refuses without writing", async () => {
		const git = fakeGit({ worktreeExists: true });
		const plan = await planRoom(baseSpec, git);
		expect(plan.ok).toBe(false);
		expect(git.addWorktreeCalls).toEqual([]);
	});
});

describe("worktreeReadyProbe (#449)", () => {
	const request = { repoPath: "/r", branch: "feat/x", baseBranch: "main", worktreePath: "/wt/x" };
	it.each([
		["on the branch", { exists: true, isRepo: true, pickedHead: "feat/x" }, true],
		["on another branch", { exists: true, isRepo: true, pickedHead: "main" }, false],
		["not a repo", { exists: true, isRepo: false, pickedHead: null }, false],
		["no folder", { exists: false, isRepo: false, pickedHead: null }, false],
	])("%s", async (_name, info, ready) => {
		const inspectFolder = vi.fn(async () => info as FolderInfoDto);
		await expect(worktreeReadyProbe({ inspectFolder }, request)()).resolves.toBe(ready);
		expect(inspectFolder).toHaveBeenCalledWith("/wt/x");
	});
});

import { describe, expect, it, vi } from "vitest";
import type { CreationOutcome } from "../creationOutcome.ts";
import type { DaemonId } from "../daemonKeys.ts";
import type { CommandDeps } from "../roomCommands.ts";
import { requestCreateRoom, requestCreateRoomOnce } from "../roomLifecycleCommands.ts";
import type { WireRoom } from "../types.ts";
import type { WorktreeRoomPlan } from "../worktreeRoom.ts";
import { createPendingRooms, type PendingJob, type PendingSettled } from "./pendingRooms.ts";

const daemon = "d-box" as DaemonId;

const plan: WorktreeRoomPlan = {
	ok: true,
	kind: "worktree",
	worktree: {
		repoPath: "/repo",
		branch: "skein/x",
		baseBranch: "main",
		worktreePath: "/repo-wt/proposed",
	},
	args: { cwd: "/repo-wt/proposed", task: "do x", harness: "claude", repoRoot: "/repo" },
	remember: { baseBranch: "main" },
};

const deferred = <T>() => {
	let resolve!: (value: T) => void;
	let reject!: (reason: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
};

/** Lets every queued continuation run. */
const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

/** A job whose `addWorktree` and `commit` answer only when the test says,
 *  one deferred per call. */
const fakeJob = () => {
	const adds: ReturnType<typeof deferred<{ path: string }>>[] = [];
	const commits: ReturnType<typeof deferred<CreationOutcome>>[] = [];
	const job = {
		daemon,
		plan,
		ids: { roomId: "s_1", harnessId: "h_1" },
		worktreeReady: vi.fn(async () => false),
		addWorktree: vi.fn(() => {
			const d = deferred<{ path: string }>();
			adds.push(d);
			return d.promise;
		}),
		commit: vi.fn((..._args: Parameters<PendingJob["commit"]>) => {
			const d = deferred<CreationOutcome>();
			commits.push(d);
			return d.promise;
		}),
		remember: vi.fn(),
	} satisfies PendingJob;
	const add = async (path = "/repo-wt/real") => {
		await flush();
		adds.at(-1)?.resolve({ path });
		await flush();
	};
	const failAdd = async (reason: unknown) => {
		await flush();
		adds.at(-1)?.reject(reason);
		await flush();
	};
	const answer = async (outcome: CreationOutcome) => {
		commits.at(-1)?.resolve(outcome);
		await flush();
	};
	const failCommit = async (reason: unknown) => {
		commits.at(-1)?.reject(reason);
		await flush();
	};
	return { job, add, failAdd, answer, failCommit };
};

const setup = () => {
	let next = 0;
	const onSettled = vi.fn((_e: PendingSettled) => {});
	const rooms = createPendingRooms({ newId: () => `p${++next}`, onSettled });
	return { rooms, onSettled };
};

describe("createPendingRooms (#449)", () => {
	it("shows the entry at once, then moves it to the room step", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		const id = rooms.start(f.job);
		expect(id).toBe("p1");
		expect(rooms.list()).toEqual([
			{
				id: "p1",
				daemon,
				name: "proposed",
				branch: "skein/x",
				baseBranch: "main",
				worktreePath: "/repo-wt/proposed",
				repoRoot: "/repo",
				state: "creating",
				step: "worktree",
			},
		]);
		await f.add();
		expect(rooms.list()[0]).toMatchObject({
			state: "creating",
			step: "room",
			name: "real",
			worktreePath: "/repo-wt/real",
		});
	});

	it("removes the entry and remembers once the room exists", async () => {
		const { rooms, onSettled } = setup();
		const f = fakeJob();
		rooms.start(f.job);
		await f.add();
		expect(f.job.commit).toHaveBeenCalledWith(
			{ ...plan.args, cwd: "/repo-wt/real", daemon },
			f.job.ids,
			false,
		);
		expect(f.job.remember).not.toHaveBeenCalled();
		await f.answer({ ok: true });
		expect(rooms.list()).toEqual([]);
		expect(f.job.remember).toHaveBeenCalledTimes(1);
		expect(onSettled).toHaveBeenCalledTimes(1);
		expect(onSettled.mock.calls[0]?.[0]).toMatchObject({
			id: "p1",
			outcome: "created",
			created: { ok: true },
		});
	});

	it("keeps a failed worktree add, with git's own text", async () => {
		const { rooms, onSettled } = setup();
		const f = fakeJob();
		rooms.start(f.job);
		await f.failAdd("branch already checked out");
		expect(rooms.list()[0]).toMatchObject({
			state: "failed",
			step: "worktree",
			error: "branch already checked out",
		});
		expect(f.job.commit).not.toHaveBeenCalled();
		expect(f.job.remember).not.toHaveBeenCalled();
		expect(onSettled.mock.calls[0]?.[0]).toMatchObject({ id: "p1", outcome: "failed" });
	});

	it("words a scope refusal plainly", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		rooms.start(f.job);
		await f.failAdd("outside_remote_scope");
		expect(rooms.list()[0]?.error).toBe("That folder is outside this host's workspace root.");
	});

	it("fails at the room step when the commit refuses or throws", async () => {
		const { rooms } = setup();
		const refused = fakeJob();
		rooms.start(refused.job);
		await refused.add();
		await refused.answer({ ok: false, error: "refused" });
		const thrown = fakeJob();
		rooms.start(thrown.job);
		await thrown.add();
		await thrown.failCommit(new Error("boom"));
		expect(rooms.list()).toMatchObject([
			{ state: "failed", step: "room", error: "refused" },
			{ state: "failed", step: "room", error: "boom" },
		]);
		expect(refused.job.remember).not.toHaveBeenCalled();
		expect(thrown.job.remember).not.toHaveBeenCalled();
	});

	it("adds the worktree again when retrying a failed add", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		const id = rooms.start(f.job);
		await f.failAdd("nope");
		rooms.retry(id);
		expect(rooms.list()[0]).toMatchObject({ state: "creating", step: "worktree" });
		expect(rooms.list()[0]).not.toHaveProperty("error");
		await f.add();
		expect(f.job.addWorktree).toHaveBeenCalledTimes(2);
		await f.answer({ ok: true });
		expect(rooms.list()).toEqual([]);
	});

	it("does not add the worktree again when retrying a failed room create", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		const id = rooms.start(f.job);
		await f.add();
		await f.answer({ ok: false, error: "refused" });
		rooms.retry(id);
		expect(rooms.list()[0]).toMatchObject({ state: "creating", step: "room" });
		await flush();
		expect(f.job.addWorktree).toHaveBeenCalledTimes(1);
		expect(f.job.commit).toHaveBeenCalledTimes(2);
		expect(f.job.commit).toHaveBeenLastCalledWith(
			{ ...plan.args, cwd: "/repo-wt/real", daemon },
			f.job.ids,
			true,
		);
		// Every attempt goes to the daemon the worktree was made on.
		expect(f.job.commit.mock.calls.map(([args]) => args.daemon)).toEqual([daemon, daemon]);
		await f.answer({ ok: true });
		expect(rooms.list()).toEqual([]);
		expect(f.job.remember).toHaveBeenCalledTimes(1);
	});

	it("treats a duplicate-id refusal on retry as created", async () => {
		const { rooms, onSettled } = setup();
		const f = fakeJob();
		const execute = vi
			.fn<CommandDeps["execute"]>()
			.mockRejectedValueOnce(new Error("daemon connection closed"))
			.mockResolvedValue({ refused: [{ index: 0, reason: "exists" }], revisions: [] });
		const commit: PendingJob["commit"] = async (_args, { roomId }, retry) => {
			const request = retry ? requestCreateRoomOnce : requestCreateRoom;
			await request("d" as DaemonId, { id: roomId } as WireRoom, { execute });
			return { ok: true };
		};
		const id = rooms.start({ ...f.job, commit });
		await f.add();
		expect(rooms.list()[0]).toMatchObject({ state: "failed", step: "room" });
		rooms.retry(id);
		await flush();
		expect(rooms.list()).toEqual([]);
		expect(onSettled.mock.calls.at(-1)?.[0]).toMatchObject({ outcome: "created" });
		expect(execute.mock.calls[1]?.[1]).toEqual(execute.mock.calls[0]?.[1]);
	});

	it("fails a first attempt that is refused as a duplicate", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		const execute = async () => ({ refused: [{ index: 0, reason: "exists" }], revisions: [] });
		const commit: PendingJob["commit"] = async (_args, { roomId }, retry) => {
			const request = retry ? requestCreateRoomOnce : requestCreateRoom;
			await request("d" as DaemonId, { id: roomId } as WireRoom, { execute });
			return { ok: true };
		};
		rooms.start({ ...f.job, commit });
		await f.add();
		await flush();
		expect(rooms.list()[0]).toMatchObject({ state: "failed", step: "room" });
		expect(rooms.list()[0]?.error).toContain("exists");
	});

	// The folder spelled another way: separators, case and a trailing slash.
	const spelled = "\\Repo-wt\\Proposed\\";

	it.each([true, false])(
		"refuses a retry when a room uses the folder (probe %s)",
		async (ready) => {
			const taken = [{ daemon, cwd: spelled }];
			const rooms = createPendingRooms({ newId: () => "p1", rooms: () => taken });
			const f = fakeJob();
			f.job.worktreeReady.mockResolvedValue(ready);
			rooms.start(f.job);
			await f.failAdd("nope");
			rooms.retry("p1");
			await flush();
			expect(rooms.list()[0]).toMatchObject({
				state: "failed",
				step: "worktree",
				error: "A room already uses the worktree at /repo-wt/proposed.",
			});
			expect(f.job.addWorktree).toHaveBeenCalledTimes(1);
			expect(f.job.commit).not.toHaveBeenCalled();
		},
	);

	it("refuses a retry when another pending job has the folder", async () => {
		const { rooms } = setup();
		const a = fakeJob();
		const b = fakeJob();
		a.job.worktreeReady.mockResolvedValue(true);
		const id = rooms.start(a.job);
		await a.failAdd("nope");
		rooms.start(b.job);
		await b.add(spelled);
		rooms.retry(id);
		await flush();
		expect(rooms.list()[0]?.error).toBe(
			"Another new room is using the worktree at /repo-wt/proposed.",
		);
		expect(a.job.addWorktree).toHaveBeenCalledTimes(1);
		expect(a.job.commit).not.toHaveBeenCalled();
	});

	it("adopts the folder when only other daemons and folders are taken", async () => {
		const taken = [
			{ daemon: "d-other" as DaemonId, cwd: "/repo-wt/proposed" },
			{ daemon, cwd: "/repo-wt/elsewhere" },
			{ daemon },
		];
		const rooms = createPendingRooms({ newId: () => "p1", rooms: () => taken });
		const f = fakeJob();
		f.job.worktreeReady.mockResolvedValue(true);
		rooms.start(f.job);
		await f.failAdd("daemon connection closed");
		rooms.retry("p1");
		await flush();
		expect(f.job.addWorktree).toHaveBeenCalledTimes(1);
		expect(f.job.commit).toHaveBeenCalledTimes(1);
	});

	it("still fails on any other refusal of a fixed-id create", async () => {
		const execute = async () => ({ refused: [{ index: 0, reason: "nope" }], revisions: [] });
		await expect(
			requestCreateRoomOnce("d" as DaemonId, { id: "s_1" } as WireRoom, { execute }),
		).rejects.toThrow("nope");
	});

	it("does not add the worktree when a retry finds it there", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		f.job.worktreeReady.mockResolvedValue(true);
		const id = rooms.start(f.job);
		await f.failAdd("daemon connection closed");
		expect(f.job.worktreeReady).not.toHaveBeenCalled();
		rooms.retry(id);
		await flush();
		expect(f.job.addWorktree).toHaveBeenCalledTimes(1);
		expect(f.job.commit).toHaveBeenCalledWith(
			{ ...plan.args, cwd: plan.worktree.worktreePath, daemon },
			f.job.ids,
			// The first room create of this job, though the job is retried.
			false,
		);
	});

	it("adds the worktree on retry when the probe throws", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		f.job.worktreeReady.mockRejectedValue(new Error("no link"));
		const id = rooms.start(f.job);
		await f.failAdd("nope");
		rooms.retry(id);
		await f.add();
		expect(f.job.worktreeReady).toHaveBeenCalledTimes(1);
		expect(f.job.addWorktree).toHaveBeenCalledTimes(2);
	});

	it("dismisses and retries only what it may", async () => {
		const { rooms } = setup();
		const f = fakeJob();
		const id = rooms.start(f.job);
		rooms.dismiss(id);
		rooms.dismiss("unknown");
		rooms.retry(id);
		rooms.retry("unknown");
		expect(rooms.list()).toHaveLength(1);
		await f.failAdd("nope");
		expect(f.job.addWorktree).toHaveBeenCalledTimes(1);
		rooms.dismiss(id);
		expect(rooms.list()).toEqual([]);
	});

	it("keeps two jobs independent", async () => {
		const { rooms } = setup();
		const a = fakeJob();
		const b = fakeJob();
		rooms.start(a.job);
		rooms.start(b.job);
		await b.failAdd("nope");
		await a.add();
		expect(rooms.list()).toMatchObject([
			{ id: "p1", state: "creating", step: "room" },
			{ id: "p2", state: "failed", step: "worktree" },
		]);
		await a.answer({ ok: true });
		expect(rooms.list()).toMatchObject([{ id: "p2" }]);
	});

	it("notifies subscribers until they unsubscribe", async () => {
		const { rooms } = setup();
		const fn = vi.fn();
		const off = rooms.subscribe(fn);
		const f = fakeJob();
		rooms.start(f.job);
		expect(fn).toHaveBeenCalledTimes(1);
		off();
		await f.add();
		expect(fn).toHaveBeenCalledTimes(1);
	});

	it("returns the same list until something changes", async () => {
		const { rooms } = setup();
		const empty = rooms.list();
		expect(rooms.list()).toBe(empty);
		const f = fakeJob();
		const id = rooms.start(f.job);
		const creating = rooms.list();
		expect(creating).not.toBe(empty);
		rooms.dismiss(id);
		expect(rooms.list()).toBe(creating);
		await f.add();
		expect(rooms.list()).not.toBe(creating);
	});

	it("does not offer a retry when only remembering failed", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const { rooms, onSettled } = setup();
		const f = fakeJob();
		f.job.remember.mockImplementation(() => {
			throw new Error("storage full");
		});
		rooms.start(f.job);
		await f.add();
		await f.answer({ ok: true });
		expect(rooms.list()).toEqual([]);
		expect(onSettled.mock.calls[0]?.[0]).toMatchObject({ outcome: "created" });
		expect(warn).toHaveBeenCalled();
		warn.mockRestore();
	});
});

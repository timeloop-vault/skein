// Rooms whose worktree is still being created (#449). `git worktree add` can
// take long, so the New Room dialog hands its plan here and closes; a
// placeholder tracks the worktree write and then the room create. Client-only
// and React-free: the daemon knows nothing of a pending room, and nothing
// here ever removes a worktree from disk.

import type { CreationOutcome, RoomIds } from "../creationOutcome.ts";
import type { DaemonId } from "../daemonKeys.ts";
import type { CreateRoomArgs } from "../NewRoomDialogTypes.ts";
import { pathScopeWording } from "../newRoomHosts/hostChoice.ts";
import { defaultRoomName } from "../roomName.ts";
import { normalizePath } from "../roomSegments.ts";
import type { WorktreeRoomPlan } from "../worktreeRoom.ts";

export interface PendingRoom {
	id: string;
	/** Where the worktree is made and the room created, fixed at start. */
	daemon: DaemonId;
	/** The name the room will have, from the worktree folder. */
	name: string;
	branch: string;
	baseBranch: string;
	/** The proposed path until the worktree exists, then the real one. */
	worktreePath: string;
	repoRoot: string;
	state: "creating" | "failed";
	/** What is running, or what failed. */
	step: "worktree" | "room";
	error?: string;
}

export interface PendingJob {
	/** Resolved by the caller, so a retry cannot pick another daemon than the
	 *  one `addWorktree` and `worktreeReady` are bound to. */
	daemon: DaemonId;
	plan: WorktreeRoomPlan;
	addWorktree: () => Promise<{ path: string }>;
	/** Whether the proposed path already holds the worktree. Asked only on a
	 *  retry: an add can succeed and its reply be lost. */
	worktreeReady: () => Promise<boolean>;
	/** Fixed for the job, so a retry after a lost reply cannot make a second
	 *  room. */
	ids: RoomIds;
	/** `retry`: an earlier commit of this job may have made the room. */
	commit: (args: CreateRoomArgs, ids: RoomIds, retry: boolean) => Promise<CreationOutcome>;
	/** Called only once the room exists (#227). */
	remember: () => void;
}

export interface PendingSettled {
	id: string;
	outcome: "created" | "failed";
	room: PendingRoom;
	created?: Extract<CreationOutcome, { ok: true }>;
}

export interface PendingRooms {
	/** The same array until something changes, for `useSyncExternalStore`. */
	list(): readonly PendingRoom[];
	subscribe(fn: () => void): () => void;
	start(job: PendingJob): string;
	/** Failed entries only; resumes at the step that failed. */
	retry(id: string): void;
	/** Failed entries only: a running git call cannot be aborted. */
	dismiss(id: string): void;
}

interface Entry {
	job: PendingJob;
	room: PendingRoom;
	/** Set once the worktree exists, so a retry does not add it again. */
	path?: string;
	/** A room create was sent, so the next one is a retry of it. */
	committed?: boolean;
}

const failureText = (err: unknown): string =>
	// Tauri rejects with plain strings.
	pathScopeWording(err instanceof Error ? err.message : String(err));

export const createPendingRooms = (opts: {
	newId: () => string;
	onSettled?: (e: PendingSettled) => void;
	/** Every known room, archived ones too: their folders are taken. */
	rooms?: () => readonly { daemon: DaemonId; cwd?: string }[];
}): PendingRooms => {
	const entries = new Map<string, Entry>();
	const listeners = new Set<() => void>();
	let snapshot: readonly PendingRoom[] = [];

	const notify = () => {
		snapshot = [...entries.values()].map((e) => e.room);
		for (const fn of listeners) fn();
	};

	const fail = (entry: Entry, error: string) => {
		entry.room = { ...entry.room, state: "failed", error };
		notify();
		opts.onSettled?.({ id: entry.room.id, outcome: "failed", room: entry.room });
	};

	/** Why a retry may not adopt (or add) this job's worktree (#449): another
	 *  room or job may have made it since the first attempt failed. */
	const takenBy = ({ room }: Entry): string | null => {
		const path = normalizePath(room.worktreePath);
		const same = (daemon: DaemonId, other: string | undefined) =>
			daemon === room.daemon && other !== undefined && normalizePath(other) === path;
		if (opts.rooms?.().some((r) => same(r.daemon, r.cwd))) {
			return `A room already uses the worktree at ${room.worktreePath}.`;
		}
		const other = [...entries.values()].some(
			(e) => e.room.id !== room.id && same(e.room.daemon, e.room.worktreePath),
		);
		return other ? `Another new room is using the worktree at ${room.worktreePath}.` : null;
	};

	const addWorktree = async (entry: Entry, retry: boolean): Promise<string> => {
		const { job } = entry;
		// Through `then` so a synchronous throw cannot settle the job before
		// `start` has returned its id.
		const next = Promise.resolve();
		if (retry) {
			const ready = await next.then(() => job.worktreeReady()).catch(() => false);
			// Asked after the probe, to see what arrived while it ran. A taken
			// folder is not added either: that only fails on the branch.
			const taken = takenBy(entry);
			if (taken) throw new Error(taken);
			if (ready) return job.plan.worktree.worktreePath;
		}
		return (await next.then(() => job.addWorktree())).path;
	};

	const run = async (entry: Entry, retry: boolean): Promise<void> => {
		let path = entry.path;
		if (path === undefined) {
			try {
				path = await addWorktree(entry, retry);
			} catch (err: unknown) {
				fail(entry, failureText(err));
				return;
			}
			entry.path = path;
			entry.room = {
				...entry.room,
				step: "room",
				name: defaultRoomName(path),
				worktreePath: path,
			};
			notify();
		}

		let created: CreationOutcome;
		try {
			const { plan, daemon, ids } = entry.job;
			const again = entry.committed === true;
			entry.committed = true;
			created = await entry.job.commit({ ...plan.args, cwd: path, daemon }, ids, again);
		} catch (err: unknown) {
			fail(entry, failureText(err));
			return;
		}
		if (!created.ok) {
			fail(entry, pathScopeWording(created.error));
			return;
		}

		try {
			entry.job.remember();
		} catch (err: unknown) {
			// The room exists: offering a retry here would create it twice.
			console.warn("could not remember the new room's choices", err);
		}
		const { id } = entry.room;
		entries.delete(id);
		notify();
		opts.onSettled?.({ id, outcome: "created", room: entry.room, created });
	};

	return {
		list: () => snapshot,
		subscribe: (fn) => {
			listeners.add(fn);
			return () => {
				listeners.delete(fn);
			};
		},
		start: (job) => {
			const id = opts.newId();
			const { worktree } = job.plan;
			const entry: Entry = {
				job,
				room: {
					id,
					daemon: job.daemon,
					name: defaultRoomName(worktree.worktreePath),
					branch: worktree.branch,
					baseBranch: worktree.baseBranch,
					worktreePath: worktree.worktreePath,
					repoRoot: worktree.repoPath,
					state: "creating",
					step: "worktree",
				},
			};
			entries.set(id, entry);
			notify();
			void run(entry, false);
			return id;
		},
		retry: (id) => {
			const entry = entries.get(id);
			if (entry?.room.state !== "failed") return;
			const { error: _, ...room } = entry.room;
			entry.room = { ...room, state: "creating" };
			notify();
			void run(entry, true);
		},
		dismiss: (id) => {
			if (entries.get(id)?.room.state !== "failed") return;
			entries.delete(id);
			notify();
		},
	};
};

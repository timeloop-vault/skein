// #758 batch 4: room todos are written by the daemon, not the webview. Every
// write sends the room's WHOLE new list as `patchRoom`, and the rooms state
// follows `skein://rooms-changed` (no local echo). With no echo, two quick
// writes would both start from the same stale list and the second would
// overwrite the first, so writes to one room run one at a time: each step
// computes its list from the latest known one, sends it, and waits (bounded)
// until the state shows what was sent. Pure and dependency-injected.

import { deepEqual } from "../roomMutations.ts";
import type { Todo } from "./model.ts";

export const TODO_WAIT_MS = 3000;
const POLL_MS = 25;

export interface TodoWriterDeps {
	/** The rooms state's list for a room; undefined when the room is gone. */
	getList: (roomId: string) => Todo[] | undefined;
	/** Sends `patchRoom` with these fields; rejects on a refusal. */
	patch: (roomId: string, fields: Record<string, unknown>) => Promise<void>;
	sleep: (ms: number) => Promise<void>;
	now: () => number;
	warn: (message: string, err?: unknown) => void;
}

export interface TodoWriter {
	/** Queues `fn` against the room's list. Writes to one room run in order. */
	enqueue: (roomId: string, fn: (list: Todo[]) => Todo[]) => void;
	/** The list as it will be once everything queued so far has run. */
	peek: (roomId: string) => Todo[];
}

interface RoomQueue {
	/** Steps queued or running. */
	pending: number;
	/** Where the last queued step leaves the list, for `peek`. */
	projected: Todo[];
	/** The queued steps not yet finished, oldest first, to rebuild `projected`. */
	queued: ((list: Todo[]) => Todo[])[];
	/** The list the last step sent, when state never showed it. */
	carried: Todo[] | undefined;
	tail: Promise<void>;
}

// Key-order-insensitive on purpose: the daemon stores todos as JSON values with
// sorted keys, so the list comes back on rooms-changed with its keys reordered.
const same = (a: Todo[], b: Todo[]) => deepEqual(a, b);

export function createTodoWriter(deps: TodoWriterDeps): TodoWriter {
	const queues = new Map<string, RoomQueue>();

	const waitForState = async (roomId: string, sent: Todo[]): Promise<boolean> => {
		const deadline = deps.now() + TODO_WAIT_MS;
		for (;;) {
			const cur = deps.getList(roomId);
			// A room that vanished has nothing left to wait for.
			if (cur === undefined || same(cur, sent)) return true;
			if (deps.now() >= deadline) return false;
			await deps.sleep(POLL_MS);
		}
	};

	const step = async (
		roomId: string,
		q: RoomQueue,
		fn: (list: Todo[]) => Todo[],
	): Promise<boolean> => {
		const stateList = deps.getList(roomId);
		if (stateList === undefined) return true;
		const base = q.carried ?? stateList;
		const next = fn(base);
		if (same(next, base)) return true;
		try {
			await deps.patch(roomId, { todos: next });
		} catch (err) {
			deps.warn(`[skein] todo write to room ${roomId} refused:`, err);
			return false;
		}
		if (await waitForState(roomId, next)) {
			q.carried = undefined;
		} else {
			deps.warn(
				`[skein] todo write to room ${roomId} not seen in the rooms state in time; carrying it forward`,
			);
			q.carried = next;
		}
		return true;
	};

	/** The projection with a failed step gone: the real base plus what is still queued. */
	const reproject = (roomId: string, q: RoomQueue): void => {
		let list = q.carried ?? deps.getList(roomId) ?? [];
		for (const fn of q.queued) list = fn(list);
		q.projected = list;
	};

	const peek = (roomId: string): Todo[] => {
		const q = queues.get(roomId);
		return q ? q.projected : (deps.getList(roomId) ?? []);
	};

	const enqueue = (roomId: string, fn: (list: Todo[]) => Todo[]): void => {
		let q = queues.get(roomId);
		if (!q) {
			q = {
				pending: 0,
				projected: deps.getList(roomId) ?? [],
				queued: [],
				carried: undefined,
				tail: Promise.resolve(),
			};
			queues.set(roomId, q);
		}
		const queue = q;
		queue.projected = fn(queue.projected);
		queue.queued.push(fn);
		queue.pending++;
		queue.tail = queue.tail
			.then(() => step(roomId, queue, fn))
			.catch((err: unknown) => {
				deps.warn(`[skein] todo write to room ${roomId} failed:`, err);
				return false;
			})
			.then((ok) => {
				queue.queued.shift();
				if (!ok) reproject(roomId, queue);
				queue.pending--;
				if (queue.pending === 0) {
					queue.carried = undefined;
					queues.delete(roomId);
				}
			});
	};

	return { enqueue, peek };
}

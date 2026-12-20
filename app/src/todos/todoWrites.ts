// #758 batch 4: room todos are written by the daemon, not the webview. Every
// write sends the room's WHOLE new list as `patchRoom`, and the rooms state
// follows `skein://rooms-changed` (no local echo). With no echo, two quick
// writes would both start from the same stale list and the second would
// overwrite the first, so writes to one room run one at a time: each step
// computes its list from the latest known one, sends it, and waits (bounded)
// until the state shows what was sent. Pure and dependency-injected.

import type { RoomKey } from "../daemonKeys.ts";
import { deepEqual } from "../roomsWire.ts";
import type { Todo } from "./model.ts";

export const TODO_WAIT_MS = 3000;
const POLL_MS = 25;

export interface TodoWriterDeps {
	/** The rooms state's list for a room; undefined when the room is gone. */
	getList: (room: RoomKey) => Todo[] | undefined;
	/** Sends `patchRoom` with these fields; rejects on a refusal. */
	patch: (room: RoomKey, fields: Record<string, unknown>) => Promise<void>;
	sleep: (ms: number) => Promise<void>;
	now: () => number;
	/**
	 * #989: true for a room of a host that is not connected. Asked when a queued
	 * step is about to run, so a write queued while the host was up is dropped,
	 * not sent, after it went away (a send could overwrite the host's real list).
	 */
	isOffline?: (room: RoomKey) => boolean;
	warn: (message: string, err?: unknown) => void;
}

export interface TodoWriter {
	/** Queues `fn` against the room's list. Writes to one room run in order. */
	enqueue: (room: RoomKey, fn: (list: Todo[]) => Todo[]) => void;
	/** The list as it will be once everything queued so far has run. */
	peek: (room: RoomKey) => Todo[];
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
	const queues = new Map<RoomKey, RoomQueue>();

	const waitForState = async (room: RoomKey, sent: Todo[]): Promise<boolean> => {
		const deadline = deps.now() + TODO_WAIT_MS;
		for (;;) {
			const cur = deps.getList(room);
			// A room that vanished has nothing left to wait for.
			if (cur === undefined || same(cur, sent)) return true;
			if (deps.now() >= deadline) return false;
			await deps.sleep(POLL_MS);
		}
	};

	const step = async (
		room: RoomKey,
		q: RoomQueue,
		fn: (list: Todo[]) => Todo[],
	): Promise<boolean> => {
		if (deps.isOffline?.(room)) return true;
		const stateList = deps.getList(room);
		if (stateList === undefined) return true;
		const base = q.carried ?? stateList;
		const next = fn(base);
		if (same(next, base)) return true;
		try {
			await deps.patch(room, { todos: next });
		} catch (err) {
			deps.warn(`[skein] todo write to room ${room} refused:`, err);
			return false;
		}
		if (await waitForState(room, next)) {
			q.carried = undefined;
		} else {
			deps.warn(
				`[skein] todo write to room ${room} not seen in the rooms state in time; carrying it forward`,
			);
			q.carried = next;
		}
		return true;
	};

	/** The projection with a failed step gone: the real base plus what is still queued. */
	const reproject = (room: RoomKey, q: RoomQueue): void => {
		let list = q.carried ?? deps.getList(room) ?? [];
		for (const fn of q.queued) list = fn(list);
		q.projected = list;
	};

	const peek = (room: RoomKey): Todo[] => {
		const q = queues.get(room);
		return q ? q.projected : (deps.getList(room) ?? []);
	};

	const enqueue = (room: RoomKey, fn: (list: Todo[]) => Todo[]): void => {
		let q = queues.get(room);
		if (!q) {
			q = {
				pending: 0,
				projected: deps.getList(room) ?? [],
				queued: [],
				carried: undefined,
				tail: Promise.resolve(),
			};
			queues.set(room, q);
		}
		const queue = q;
		queue.projected = fn(queue.projected);
		queue.queued.push(fn);
		queue.pending++;
		queue.tail = queue.tail
			.then(() => step(room, queue, fn))
			.catch((err: unknown) => {
				deps.warn(`[skein] todo write to room ${room} failed:`, err);
				return false;
			})
			.then((ok) => {
				queue.queued.shift();
				if (!ok) reproject(room, queue);
				queue.pending--;
				if (queue.pending === 0) {
					queue.carried = undefined;
					queues.delete(room);
				}
			});
	};

	return { enqueue, peek };
}

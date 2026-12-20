// The manual todo list (#335), one hook mounted once in the main window.
// Room todos live on `Room.todos`, which the daemon owns since #758 batch 4:
// every write is a `patchRoom` with the whole list, serialized per room
// (todoWrites.ts), and the rooms state follows `rooms-changed`. Global ones
// go through useGlobalTodos. The visible list is recomputed on every change
// (no timer), which is also when done-retention pruning runs.

import { useCallback, useMemo, useRef } from "react";
import type { HarnessKey, RoomKey } from "../daemonKeys.ts";
import { localDaemonId } from "../localDaemon.ts";
import { patchRoom } from "../roomPatch.ts";
import type { Room } from "../types.ts";
import {
	addTodo,
	makeTodo,
	pruneDone,
	removeTodo,
	setDone as setDoneIn,
	setNote as setNoteIn,
	type Todo,
	type TodoScope,
	type VisibleTodo,
	visibleTodos,
} from "./model.ts";
import { createTodoWriter } from "./todoWrites.ts";
import { useGlobalTodos } from "./useGlobalTodos.ts";

/**
 * Mutations a Control Center view can ask for. `room` locates a room-scope
 * todo; the todo items themselves keep bare ids (the daemon's record).
 */
export interface TodoActions {
	setDone: (scope: TodoScope, id: string, done: boolean, room?: RoomKey) => void;
	setNote: (scope: TodoScope, id: string, note: string, room?: RoomKey) => void;
	remove: (scope: TodoScope, id: string, room?: RoomKey) => void;
}

export interface TodosApi extends TodoActions {
	visible: VisibleTodo[];
	/** Adds a todo for the room (+ harness). False when an open one already exists. */
	add: (scope: TodoScope, room: RoomKey, harness?: HarnessKey) => boolean;
}

/**
 * `isOffline` (#989): a room of a host that is not connected is a cached stub,
 * and a whole-list write for it could replace the host's real list once it
 * reconnects, so room-scope writes for it do nothing.
 */
export function useTodos(rooms: Room[], isOffline: (room: RoomKey) => boolean): TodosApi {
	const { todos: globalTodos, setTodos: setGlobal } = useGlobalTodos();
	const roomsRef = useRef(rooms);
	roomsRef.current = rooms;
	const offlineRef = useRef(isOffline);
	offlineRef.current = isOffline;
	const globalRef = useRef(globalTodos);
	globalRef.current = globalTodos;

	const visible = useMemo(
		() => visibleTodos(rooms, globalTodos, Date.now(), localDaemonId()),
		[rooms, globalTodos],
	);

	const writer = useMemo(
		() =>
			createTodoWriter({
				getList: (key) => {
					const room = roomsRef.current.find((r) => r.key === key);
					return room ? (room.todos ?? []) : undefined;
				},
				patch: (key, fields) =>
					patchRoom(key, fields, {
						localRevision: (k) => roomsRef.current.find((r) => r.key === k)?.revision,
					}),
				sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
				now: () => Date.now(),
				isOffline: (key) => offlineRef.current(key),
				warn: (message, err) => console.warn(message, err),
			}),
		[],
	);

	const mutate = useCallback(
		(scope: TodoScope, room: RoomKey | undefined, fn: (list: Todo[]) => Todo[]) => {
			// Every write prunes done todos past their retention.
			const apply = (l: Todo[]) => pruneDone(fn(l), Date.now());
			if (scope === "global") {
				setGlobal(apply);
				return;
			}
			if (room !== undefined && !offlineRef.current(room)) writer.enqueue(room, apply);
		},
		[setGlobal, writer],
	);

	const add = useCallback(
		(scope: TodoScope, roomKey: RoomKey, harnessKey?: HarnessKey): boolean => {
			const room = roomsRef.current.find((r) => r.key === roomKey);
			if (!room) return false;
			if (scope === "room" && offlineRef.current(roomKey)) return false;
			const harness =
				harnessKey === undefined ? undefined : room.harnesses.find((h) => h.key === harnessKey);
			const todo = makeTodo({ room, harness, now: Date.now(), id: crypto.randomUUID() });
			// For a room the check sees what is already queued, so a second add in
			// the same tick is refused as a duplicate. Nothing is written locally.
			const current = scope === "global" ? globalRef.current : writer.peek(roomKey);
			const { list, added } = addTodo(current, todo);
			if (!added) return false;
			// Global: keep the ref current so a second add in the same tick sees this one.
			if (scope === "global") globalRef.current = list;
			// Applied against the latest list (addTodo dedupes again) so queued
			// setDone/setNote/remove are not clobbered.
			mutate(scope, roomKey, (l) => addTodo(l, todo).list);
			return true;
		},
		[mutate, writer],
	);

	const setDone = useCallback(
		(scope: TodoScope, id: string, done: boolean, room?: RoomKey) =>
			mutate(scope, room, (l) => setDoneIn(l, id, done, Date.now())),
		[mutate],
	);
	const setNote = useCallback(
		(scope: TodoScope, id: string, note: string, room?: RoomKey) =>
			mutate(scope, room, (l) => setNoteIn(l, id, note)),
		[mutate],
	);
	const remove = useCallback(
		(scope: TodoScope, id: string, room?: RoomKey) => mutate(scope, room, (l) => removeTodo(l, id)),
		[mutate],
	);

	return { visible, add, setDone, setNote, remove };
}

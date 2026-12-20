// #989: a room of a host that is not connected takes no todo writes, and one
// queued while the host was up is dropped when the host is gone by its turn.

import { describe, expect, it } from "vitest";
import { roomKey } from "../daemonKeys.ts";
import { TEST_DAEMON } from "../testDaemon.ts";
import { todoAddMessage } from "./addFeedback.ts";
import { addTodo, type Todo } from "./model.ts";
import { createTodoWriter } from "./todoWrites.ts";

const R1 = roomKey(TEST_DAEMON, "r1");
const todo = (id: string): Todo => ({ id, createdMs: 1, title: id, roomId: "r1" });

describe("todo writer with an offline room", () => {
	it("drops a queued write once the room is offline at its turn", async () => {
		let offline = false;
		const sent: Todo[][] = [];
		const writer = createTodoWriter({
			getList: () => [],
			patch: async (_room, fields) => {
				sent.push(fields.todos as Todo[]);
			},
			sleep: async () => {},
			now: () => 0,
			isOffline: () => offline,
			warn: () => {},
		});
		writer.enqueue(R1, (l) => addTodo(l, todo("a")).list);
		offline = true; // the host drops before the queue reaches the step
		await new Promise((r) => setTimeout(r, 0));
		expect(sent).toEqual([]);
	});

	it("still sends when the room is online", async () => {
		const sent: Todo[][] = [];
		let state: Todo[] = [];
		const writer = createTodoWriter({
			getList: () => state,
			patch: async (_room, fields) => {
				state = fields.todos as Todo[];
				sent.push(state);
			},
			sleep: async () => {},
			now: () => 0,
			isOffline: () => false,
			warn: () => {},
		});
		writer.enqueue(R1, (l) => addTodo(l, todo("a")).list);
		await new Promise((r) => setTimeout(r, 0));
		expect(sent).toHaveLength(1);
	});
});

describe("todoAddMessage", () => {
	it("names the missing connection instead of claiming success", () => {
		expect(todoAddMessage("room", false, true)).toMatch(/not connected/);
		expect(todoAddMessage("room", true, true)).toMatch(/not connected/);
	});
	it("is unchanged for an online room and for global todos", () => {
		expect(todoAddMessage("room", true)).toBe("Added to room todos");
		expect(todoAddMessage("global", false, true)).toBe("Already in global todos");
	});
});

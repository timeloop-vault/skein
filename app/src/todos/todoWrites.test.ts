import { describe, expect, it } from "vitest";
import { addTodo, removeTodo, setDone, type Todo } from "./model.ts";
import { createTodoWriter, TODO_WAIT_MS } from "./todoWrites.ts";

const todo = (id: string, harnessId?: string): Todo => {
	const t: Todo = { id, createdMs: 1, title: id, roomId: "r1" };
	if (harnessId) t.harnessId = harnessId;
	return t;
};

const sortKeys = (t: Todo): Todo =>
	Object.fromEntries(Object.entries(t).sort(([a], [b]) => a.localeCompare(b))) as unknown as Todo;

/** A fake daemon: patches land in `state` after `echoMs` of fake time. */
function setup(opts: { echo?: boolean; sortKeys?: boolean; refuse?: (n: number) => boolean } = {}) {
	const state = new Map<string, Todo[]>([
		["r1", []],
		["r2", []],
	]);
	const sent: { roomId: string; list: Todo[] }[] = [];
	const warnings: string[] = [];
	let clock = 0;
	const writer = createTodoWriter({
		getList: (id) => state.get(id),
		patch: async (roomId, fields) => {
			const n = sent.length;
			sent.push({ roomId, list: fields.todos as Todo[] });
			if (opts.refuse?.(n)) throw new Error("refused");
			if (opts.echo !== false) {
				const list = fields.todos as Todo[];
				// The daemon hands objects back with their keys sorted.
				state.set(roomId, opts.sortKeys ? list.map(sortKeys) : list);
			}
		},
		sleep: async (ms) => {
			clock += ms;
			await Promise.resolve();
		},
		now: () => clock,
		warn: (m) => warnings.push(m),
	});
	const settle = () => new Promise((r) => setTimeout(r, 0));
	return { state, sent, warnings, writer, settle, clock: () => clock };
}

describe("todo writer", () => {
	it("two adds queued back to back both end up in the second patch", async () => {
		const s = setup();
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("b", "h2")).list);
		await s.settle();
		expect(s.sent).toHaveLength(2);
		expect(s.sent[1]?.list.map((t) => t.id)).toEqual(["a", "b"]);
	});

	it("add then setDone on the new id keeps both changes", async () => {
		const s = setup();
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a")).list);
		s.writer.enqueue("r1", (l) => setDone(l, "a", true, 99));
		await s.settle();
		expect(s.sent[1]?.list).toEqual([{ ...todo("a"), doneMs: 99 }]);
	});

	it("a refused patch drops only its own step", async () => {
		const s = setup({ refuse: (n) => n === 0 });
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("b", "h2")).list);
		await s.settle();
		expect(s.sent).toHaveLength(2);
		expect(s.sent[1]?.list.map((t) => t.id)).toEqual(["b"]);
		expect(s.warnings.length).toBe(1);
	});

	it("peek after a refused first step with a second still queued shows only the second", async () => {
		const s = setup({ refuse: (n) => n === 0 });
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("b", "h2")).list);
		expect(s.writer.peek("r1").map((t) => t.id)).toEqual(["a", "b"]);
		await s.settle();
		expect(s.writer.peek("r1").map((t) => t.id)).toEqual(["b"]);
		expect(s.warnings).toHaveLength(1);
		expect(s.sent[1]?.list.map((t) => t.id)).toEqual(["b"]);
	});

	it("a wait timeout carries the sent list forward", async () => {
		const s = setup({ echo: false });
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("b", "h2")).list);
		await s.settle();
		expect(s.sent[1]?.list.map((t) => t.id)).toEqual(["a", "b"]);
		expect(s.clock()).toBeGreaterThanOrEqual(TODO_WAIT_MS);
		expect(s.warnings.some((w) => w.includes("carrying"))).toBe(true);
	});

	it("writes to two rooms do not block each other", async () => {
		const s = setup({ echo: false });
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a")).list);
		s.writer.enqueue("r2", (l) => addTodo(l, { ...todo("b"), roomId: "r2" }).list);
		await s.settle();
		// r1 is stuck waiting for its echo, r2 was sent anyway and its base is empty.
		expect(s.sent.map((p) => p.roomId)).toEqual(["r1", "r2"]);
		expect(s.sent[1]?.list.map((t) => t.id)).toEqual(["b"]);
	});

	it("removing the last todo sends an empty list", async () => {
		const s = setup();
		s.state.set("r1", [todo("a")]);
		s.writer.enqueue("r1", (l) => removeTodo(l, "a"));
		await s.settle();
		expect(s.sent).toEqual([{ roomId: "r1", list: [] }]);
	});

	it("peek shows queued results and falls back to state when idle", async () => {
		const s = setup();
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a")).list);
		expect(s.writer.peek("r1").map((t) => t.id)).toEqual(["a"]);
		await s.settle();
		expect(s.writer.peek("r1").map((t) => t.id)).toEqual(["a"]);
	});

	it("a state with the same todos in another key order resolves the wait at once", async () => {
		const s = setup({ sortKeys: true });
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("b", "h2")).list);
		await s.settle();
		expect(s.sent).toHaveLength(2);
		expect(s.warnings).toEqual([]);
		expect(s.clock()).toBeLessThan(TODO_WAIT_MS);
	});

	it("a no-op check ignores key order", async () => {
		const s = setup();
		s.state.set("r1", [{ title: "a", roomId: "r1", id: "a", createdMs: 1 }]);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a")).list);
		await s.settle();
		expect(s.sent).toEqual([]);
	});

	it("a failed add leaves no trace in peek and a re-add is sent", async () => {
		const s = setup({ refuse: (n) => n === 0 });
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		expect(s.writer.peek("r1").map((t) => t.id)).toEqual(["a"]);
		await s.settle();
		expect(s.writer.peek("r1")).toEqual([]);
		s.writer.enqueue("r1", (l) => addTodo(l, todo("a", "h1")).list);
		await s.settle();
		expect(s.sent).toHaveLength(2);
		expect(s.sent[1]?.list.map((t) => t.id)).toEqual(["a"]);
	});

	it("sends nothing for a no-op or a missing room", async () => {
		const s = setup();
		s.writer.enqueue("r1", (l) => setDone(l, "nope", true, 1));
		s.writer.enqueue("gone", (l) => addTodo(l, todo("a")).list);
		await s.settle();
		expect(s.sent).toEqual([]);
	});
});

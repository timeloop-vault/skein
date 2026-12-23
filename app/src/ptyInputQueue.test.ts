import { describe, expect, it, vi } from "vitest";
import { createPtyInputQueue, type PtyInputSink, replayedPaste } from "./ptyInputQueue.ts";

/** A sink that logs; `defer` makes every write wait until released. */
function fakeSink(defer = false) {
	const log: string[] = [];
	const waiting: Array<{ resolve(): void; reject(): void }> = [];
	const write = () =>
		defer
			? new Promise<void>((resolve, reject) => {
					waiting.push({ resolve, reject: () => reject(new Error("write failed")) });
				})
			: undefined;
	const sink: PtyInputSink = {
		key: (k) => {
			log.push(`key ${k}`);
		},
		data: (d, f) => {
			log.push(`data ${d}${f.keyed ? " keyed" : ""}${f.replayed ? " replayed" : ""}`);
			return write();
		},
		newline: () => {
			log.push("newline");
			return write();
		},
	};
	return { sink, log, waiting };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

function typeKey(q: ReturnType<typeof createPtyInputQueue>, k: string) {
	q.key(k);
	q.data(k);
}

describe("createPtyInputQueue", () => {
	it("replays key, data and newline once each, in order", async () => {
		const q = createPtyInputQueue();
		const { sink, log } = fakeSink();
		typeKey(q, "a");
		q.newline();
		q.data("pasted");
		expect(log).toEqual([]);
		q.goLive(sink);
		await tick();
		q.goLive(sink);
		await tick();
		expect(log).toEqual(["key a", "data a keyed replayed", "newline", "data pasted replayed"]);
	});

	it("passes straight through once live, synchronously", () => {
		const q = createPtyInputQueue();
		const { sink, log } = fakeSink(true);
		q.goLive(sink);
		typeKey(q, "a");
		q.newline();
		q.data("\x1b[I");
		expect(log).toEqual(["key a", "data a keyed", "newline", "data \x1b[I"]);
	});

	it("drains one write at a time, new input going behind", async () => {
		const q = createPtyInputQueue();
		const { sink, log, waiting } = fakeSink(true);
		q.data("one");
		q.data("two");
		q.goLive(sink);
		expect(log).toEqual(["data one replayed"]);
		q.data("\x1b[I");
		waiting[0]?.resolve();
		await tick();
		expect(log).toEqual(["data one replayed", "data two replayed"]);
		waiting[1]?.resolve();
		await tick();
		waiting[2]?.resolve();
		await tick();
		q.data("four");
		expect(log.slice(2)).toEqual(["data \x1b[I replayed", "data four"]);
	});

	it("keeps draining after a rejected write", async () => {
		const q = createPtyInputQueue();
		const { sink, log, waiting } = fakeSink(true);
		q.data("one");
		q.data("two");
		q.goLive(sink);
		waiting[0]?.reject();
		await tick();
		expect(log).toEqual(["data one replayed", "data two replayed"]);
	});

	it("close before goLive drops everything", () => {
		const q = createPtyInputQueue();
		const { sink, log } = fakeSink();
		typeKey(q, "a");
		q.close();
		q.goLive(sink);
		typeKey(q, "b");
		q.newline();
		expect(log).toEqual([]);
	});

	it("close during a drain stops before the next write", async () => {
		const q = createPtyInputQueue();
		const { sink, log, waiting } = fakeSink(true);
		q.data("one");
		q.data("two");
		q.goLive(sink);
		q.close();
		waiting[0]?.resolve();
		await tick();
		q.data("three");
		expect(log).toEqual(["data one replayed"]);
	});

	it("close after live stops forwarding", () => {
		const q = createPtyInputQueue();
		const { sink, log } = fakeSink();
		q.goLive(sink);
		q.close();
		typeKey(q, "a");
		q.newline();
		expect(log).toEqual([]);
	});

	it("drops unkeyed reports while buffering but keeps keyed ones", async () => {
		const q = createPtyInputQueue();
		const { sink, log } = fakeSink();
		for (const d of ["\x1b[I", "\x1b[O", "\x1b[1;1R", "\x1b[?1;2c", "\x1b[<0;1;1M"]) q.data(d);
		typeKey(q, "\x1bP");
		q.goLive(sink);
		await tick();
		expect(log).toEqual(["key \x1bP", "data \x1bP keyed replayed"]);
	});

	it("is live synchronously when nothing is queued", () => {
		const q = createPtyInputQueue();
		const data = vi.fn();
		q.goLive({ key: vi.fn(), data, newline: vi.fn() });
		q.data("x");
		expect(data).toHaveBeenCalledWith("x", { replayed: false, keyed: false });
	});
});

describe("replayedPaste", () => {
	const paste = { replayed: true, keyed: false };

	it("frames replayed text like xterm when the child wants it", () => {
		expect(replayedPaste("a\rb\x1b[31m", paste, true)).toEqual({
			pasted: true,
			data: "\x1b[200~a\rb\u241b[31m\x1b[201~",
		});
	});

	it("leaves it unframed when the mode is off", () => {
		expect(replayedPaste("a\rb", paste, false)).toEqual({ pasted: true, data: "a\rb" });
	});

	it.each([
		["live", "text", { replayed: false, keyed: false }],
		["keyed", "a", { replayed: true, keyed: true }],
		["already framed", "\x1b[200~x\x1b[201~", paste],
		["arrows", "\x1b[A\x1b[A\x1b[A", paste],
		["focus", "\x1b[I", paste],
		["reply", "\x1b[1;1R", paste],
		["mouse", "\x1b[<0;1;1M", paste],
	])("does not treat %s input as a paste", (_name, data, flags) => {
		expect(replayedPaste(data, flags, true)).toEqual({ pasted: false, data });
	});
});

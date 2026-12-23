import type { Terminal } from "@xterm/xterm";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { type DaemonId, harnessKey } from "./daemonKeys.ts";
import { harnessInput } from "./harnessInput.ts";
import { createPtyInputQueue } from "./ptyInputQueue.ts";
import { createOutputGate } from "./terminalOutputGate.ts";
import {
	createPtyInputSink,
	readVisibleScreen,
	type ScreenTerm,
	subscribePtyInput,
} from "./terminalSpawnInput.ts";

function fakeInputTerm() {
	let onData = (_: string) => {};
	let onKey = (_: { key: string }) => {};
	const term = {
		modes: { bracketedPasteMode: false },
		onData: (fn: typeof onData) => {
			onData = fn;
		},
		onKey: (fn: typeof onKey) => {
			onKey = fn;
		},
	};
	return {
		term: term as unknown as Terminal,
		type(key: string) {
			onKey({ key });
			onData(key);
		},
	};
}

const calls = (cmd: string) => invokeMock.mock.calls.filter((c) => c[0] === cmd).map((c) => c[1]);

beforeEach(() => {
	invokeMock.mockReset();
	invokeMock.mockResolvedValue(null);
});

describe("input typed before the PTY is attached (#950)", () => {
	it("is written and reported once per key, in order, at replay", async () => {
		const { term, type } = fakeInputTerm();
		const queue = createPtyInputQueue();
		subscribePtyInput(term, queue);
		for (const k of ["h", "i", "\r"]) type(k);
		expect(invokeMock).not.toHaveBeenCalled();

		const key = harnessKey("d" as DaemonId, "h1");
		queue.goLive(createPtyInputSink(term, key, "pty-1", { current: 7 }));
		await new Promise((r) => setTimeout(r, 0));

		expect(calls("pty_write")).toEqual(
			["h", "i", "\r"].map((data) => ({ daemon: "d", id: "pty-1", data, attachId: 7 })),
		);
		expect(calls("harness_phase_input").map((a) => a.input)).toEqual(
			["h", "i", "\r"].map((data) => ({ kind: "input", data, emptyComposer: false })),
		);
	});
});

const settle = () => new Promise((r) => setTimeout(r, 0));

/** A term with a sink for harness `n`, and a queue already subscribed to it. */
function attaching(n: string) {
	const fake = fakeInputTerm();
	const queue = createPtyInputQueue();
	subscribePtyInput(fake.term, queue);
	const key = harnessKey("d" as DaemonId, n);
	const sink = createPtyInputSink(fake.term, key, "pty-1", { current: 7 });
	return { ...fake, queue, key, sink };
}

const written = () => calls("pty_write").map((a) => a.data);

describe("the sink and the output gate (#950)", () => {
	it("delivers queued input in a hidden pane with steady output, after the output", () => {
		vi.useFakeTimers();
		try {
			const log: string[] = [];
			const gate = createOutputGate(
				{
					write(data, onParsed) {
						if (data) log.push(`out ${data}`);
						onParsed?.();
					},
				},
				true,
			);
			const queue = createPtyInputQueue();
			queue.data("typed");
			for (const chunk of ["a", "b", "c"]) {
				gate.write(chunk);
				vi.advanceTimersByTime(100);
			}
			const data = (d: string) => {
				log.push(`in ${d}`);
			};
			gate.inOrder(() => queue.goLive({ key: vi.fn(), data, newline: vi.fn() }));
			expect(log).toEqual([]);
			gate.flush();
			expect(log).toEqual(["out abc", "in typed"]);
			gate.dispose();
		} finally {
			vi.useRealTimers();
		}
	});

	it("writes one ESC CR for a newline and notes it in the draft", () => {
		const { sink, key } = attaching("newline");
		const note = vi.spyOn(harnessInput, "noteDraftEvent");
		sink.newline();
		expect(calls("pty_write")).toEqual([{ daemon: "d", id: "pty-1", data: "\x1b\r", attachId: 7 }]);
		expect(note.mock.calls).toEqual([[key, { type: "key", key: "\x1b\r" }]]);
		note.mockRestore();
	});

	it.each([
		["on", true, "\x1b[200~a\rb\x1b[201~"],
		["off", false, "a\rb"],
	])("replays a paste with bracketed paste %s", async (name, mode, expected) => {
		const { term, queue, key, sink } = attaching(`paste-${name}`);
		// Only `onData`: a paste has no `onKey`.
		queue.data("a\rb");
		(term.modes as { bracketedPasteMode: boolean }).bracketedPasteMode = mode;
		queue.goLive(sink);
		await settle();
		expect(written()).toEqual([expected]);
		expect(harnessInput.draft(key).kind).toBe("unknown");
	});

	it("does not call Enter after a replayed paste an empty composer", async () => {
		const { queue, sink } = attaching("paste-enter");
		queue.data("pasted text");
		queue.key("\r");
		queue.data("\r");
		queue.goLive(sink);
		await settle();
		expect(written()).toEqual(["pasted text", "\r"]);
		expect(calls("harness_phase_input").map((a) => a.input)).toEqual([
			{ kind: "input", data: "\r", emptyComposer: false },
		]);
	});
});

function fakeTerm(lines: (string[] | null)[], cols: number): ScreenTerm {
	return {
		rows: lines.length,
		cols,
		buffer: {
			active: {
				baseY: 2,
				cursorX: 1,
				cursorY: 0,
				getNullCell: () => ({}) as never,
				getLine: (y: number) => {
					const l = lines[y - 2];
					if (!l) return undefined;
					return {
						getCell: (x: number) => {
							const ch = l[x];
							if (ch === undefined) return undefined;
							return { getChars: () => ch, isDim: () => (ch === "d" ? 1 : 0) };
						},
					} as never;
				},
			},
		},
	};
}

describe("readVisibleScreen", () => {
	it("reads cells from baseY and reports the cursor", () => {
		const s = readVisibleScreen(fakeTerm([["a", "d"]], 2));
		expect(s).toEqual({
			rows: [
				[
					{ ch: "a", dim: false },
					{ ch: "d", dim: true },
				],
			],
			cursorX: 1,
			cursorY: 0,
		});
	});
	it("is null when a line is missing", () => {
		expect(readVisibleScreen(fakeTerm([["a"], null], 1))).toBeNull();
	});
	it("is null when a cell is missing", () => {
		expect(readVisibleScreen(fakeTerm([["a"]], 2))).toBeNull();
	});
});

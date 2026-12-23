// #950: holds what the user types while a pane is still attaching, then writes
// it once and in order. Pure (no xterm, Tauri or DOM): the terminal feeds it,
// the sink (terminalSpawnInput.ts) writes.
//
// buffering -> draining -> live; `close()` is terminal from any of them.

import { classifyInput, isTerminalReply } from "./ptyLatency.ts";

export interface PtyInputSink {
	/** A real keypress (xterm's `onKey`): reporting only, writes nothing. */
	key(key: string): void;
	/** `replayed`: it waited in the queue. `keyed`: `key` carried the same bytes. */
	data(data: string, flags: { replayed: boolean; keyed: boolean }): unknown;
	/** Shift/Alt+Enter, which bypasses xterm. */
	newline(): unknown;
}

export interface PtyInputQueue {
	key(key: string): void;
	data(data: string): void;
	newline(): void;
	goLive(sink: PtyInputSink): void;
	/** Drops what is queued; everything after is a no-op. */
	close(): void;
}

type Item =
	| { kind: "key"; key: string }
	| { kind: "data"; data: string; keyed: boolean }
	| { kind: "newline" };

const isFocusReport = (data: string) => data === "\x1b[I" || data === "\x1b[O";

// Cursor and function keys, one or more (the wheel on the alt screen sends
// arrows without an `onKey`).
// biome-ignore lint/suspicious/noControlCharactersInRegex: matching control characters is the point
const KEY_SEQUENCES_RE = /^(?:\x1b[[O][\d;]*[A-Za-z~])+$/;

/** A replayed, unkeyed chunk of text is a paste or an IME commit. xterm had not
 *  parsed the daemon's frames when it produced it, so it may not have known the
 *  child wants bracketed paste; unframed, a multi-line paste would submit line
 *  by line. `bracketed` is the mode now; the framing matches xterm's own. */
export function replayedPaste(
	data: string,
	flags: { replayed: boolean; keyed: boolean },
	bracketed: boolean,
): { pasted: boolean; data: string } {
	const pasted =
		flags.replayed &&
		!flags.keyed &&
		!data.startsWith("\x1b[200~") &&
		!KEY_SEQUENCES_RE.test(data) &&
		!isTerminalReply(data) &&
		classifyInput(data) !== "mouse";
	if (!pasted || !bracketed) return { pasted, data };
	return { pasted, data: `\x1b[200~${data.replaceAll("\x1b", "\u241b")}\x1b[201~` };
}

export function createPtyInputQueue(): PtyInputQueue {
	let state: "buffering" | "draining" | "live" | "closed" = "buffering";
	let sink: PtyInputSink | null = null;
	let items: Item[] = [];
	// xterm fires `onKey`, then `onData` synchronously with the same string.
	let lastKey: string | null = null;

	const run = (to: PtyInputSink, item: Item, replayed: boolean) => {
		if (item.kind === "key") return to.key(item.key);
		if (item.kind === "newline") return to.newline();
		return to.data(item.data, { replayed, keyed: item.keyed });
	};

	// One write at a time, so a burst cannot reorder over IPC. Chunks are
	// written separately because Claude Code reads "hello\r" in one chunk as
	// pasted text; a child not reading yet may still receive them together.
	const drain = async (to: PtyInputSink) => {
		while (state === "draining") {
			const item = items.shift();
			if (!item) {
				state = "live";
				return;
			}
			try {
				const pending = run(to, item, true);
				if (pending) await pending;
			} catch {
				// one failed write must not strand the rest
			}
		}
	};

	const push = (item: Item) => {
		if (state === "closed") return;
		if (state === "live" && sink) void run(sink, item, false);
		else items.push(item);
	};

	return {
		key(key) {
			lastKey = key;
			push({ kind: "key", key });
		},
		data(data) {
			const keyed = lastKey === data;
			lastKey = null;
			// Attach-window noise, not the user's input. Keyed data stays:
			// `isTerminalReply` also matches Alt+P, Alt+] and Shift+F3.
			if (
				state === "buffering" &&
				!keyed &&
				(isFocusReport(data) || isTerminalReply(data) || classifyInput(data) === "mouse")
			) {
				return;
			}
			push({ kind: "data", data, keyed });
		},
		newline() {
			lastKey = null;
			push({ kind: "newline" });
		},
		goLive(to) {
			if (state !== "buffering") return;
			sink = to;
			state = "draining";
			void drain(to);
		},
		close() {
			state = "closed";
			items = [];
			sink = null;
		},
	};
}

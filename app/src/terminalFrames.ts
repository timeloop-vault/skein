// The viewer half of the daemon-owned terminal (#808, design in
// docs/skeind-terminal-design.md). The daemon owns the grid and sends frames
// drawn for it, so the widget follows the daemon's grid; the view only
// proposes a size (a debounced pty_resize) and resizes the widget when a
// `grid` event says so, in stream order with the data. No Tauri or DOM
// imports: everything is injected.

import type { GateTimers, OutputGate } from "./terminalOutputGate.ts";

export interface FrameSize {
	rows: number;
	cols: number;
}

export interface FrameTerm {
	readonly rows: number;
	readonly cols: number;
	resize(cols: number, rows: number): void;
}

export interface FrameViewDeps {
	term: FrameTerm;
	gate: Pick<OutputGate, "inOrder">;
	/** The size the pane would fit, or null when it cannot be measured. */
	propose(): FrameSize | null;
	/** True when the resize really went out (false: ids not known yet). */
	sendResize(rows: number, cols: number): boolean;
	/** True when a redraw request can go out (the ids are known). */
	canRedraw(): boolean;
	/** True when the request really went out. */
	requestRedraw(): boolean;
	timers?: GateTimers;
	debounceMs?: number;
}

export interface FrameView {
	onGrid(rows: number, cols: number): void;
	proposeSize(): void;
	/** The size the attach call sent; the first "last sent" size. */
	noteAttachSize(rows: number, cols: number): void;
	/** True when a redraw request can go out now. */
	canRedraw(): boolean;
	/** Asks the daemon for a redraw; false when nothing was sent. */
	requestRedraw(): boolean;
	dispose(): void;
}

const DEFAULT_DEBOUNCE_MS = 80;
const MIN_ROWS = 1;
const MIN_COLS = 2;

const defaultTimers: GateTimers = {
	setTimeout: (fn, ms) => globalThis.setTimeout(fn, ms),
	clearTimeout: (h) => globalThis.clearTimeout(h as number),
};

const same = (a: FrameSize, b: FrameSize) => a.rows === b.rows && a.cols === b.cols;

export function createFrameView(deps: FrameViewDeps): FrameView {
	const { term, gate } = deps;
	const timers = deps.timers ?? defaultTimers;
	const debounceMs = deps.debounceMs ?? DEFAULT_DEBOUNCE_MS;

	let disposed = false;
	let timer: unknown = null;
	// What the daemon was last told; unknown until the attach call's size is noted.
	let lastSent: FrameSize | null = null;
	const isLast = (s: FrameSize) => lastSent !== null && same(s, lastSent);

	const clearTimer = () => {
		if (timer !== null) {
			timers.clearTimeout(timer);
			timer = null;
		}
	};

	return {
		onGrid(rows, cols) {
			if (disposed) return;
			if (rows < MIN_ROWS || cols < MIN_COLS) return;
			gate.inOrder(() => {
				if (term.rows === rows && term.cols === cols) return;
				try {
					term.resize(cols, rows);
				} catch {
					// the terminal is being torn down
				}
			});
		},
		proposeSize() {
			if (disposed) return;
			const first = deps.propose();
			if (!first || isLast(first)) return;
			clearTimer();
			timer = timers.setTimeout(() => {
				timer = null;
				if (disposed) return;
				const next = deps.propose();
				if (!next || isLast(next)) return;
				if (deps.sendResize(next.rows, next.cols)) {
					lastSent = { rows: next.rows, cols: next.cols };
				}
			}, debounceMs);
		},
		noteAttachSize(rows, cols) {
			lastSent = { rows, cols };
		},
		canRedraw() {
			return !disposed && deps.canRedraw();
		},
		requestRedraw() {
			if (disposed) return false;
			return deps.requestRedraw();
		},
		dispose() {
			disposed = true;
			clearTimer();
		},
	};
}

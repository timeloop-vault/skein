import { describe, expect, it, vi } from "vitest";
import { createFrameView } from "./terminalFrames.ts";

function setup() {
	const term = {
		rows: 24,
		cols: 80,
		resize: vi.fn((c: number, r: number) => {
			term.cols = c;
			term.rows = r;
		}),
	};
	const queue: Array<() => void> = [];
	const gate = { inOrder: (fn: () => void) => queue.push(fn) };
	let proposed: { rows: number; cols: number } | null = { rows: 24, cols: 80 };
	let now = 0;
	let id = 1;
	const pending = new Map<number, { at: number; fn: () => void }>();
	const timers = {
		setTimeout(fn: () => void, ms: number) {
			pending.set(id, { at: now + ms, fn });
			return id++;
		},
		clearTimeout(h: unknown) {
			pending.delete(h as number);
		},
	};
	const advance = (ms: number) => {
		now += ms;
		for (const [k, t] of [...pending]) {
			if (t.at <= now) {
				pending.delete(k);
				t.fn();
			}
		}
	};
	const sendResize = vi.fn(() => true);
	const requestRedraw = vi.fn();
	const view = createFrameView({
		term,
		gate,
		propose: () => proposed,
		sendResize,
		requestRedraw,
		timers,
	});
	return {
		view,
		term,
		queue,
		advance,
		sendResize,
		requestRedraw,
		pending,
		setProposed: (p: { rows: number; cols: number } | null) => {
			proposed = p;
		},
	};
}

describe("createFrameView", () => {
	it("resizes the terminal to the grid in stream order, and marks frames", () => {
		const s = setup();
		s.view.onGrid(30, 100);
		expect(s.view.isFrames()).toBe(true);
		expect(s.term.resize).not.toHaveBeenCalled();
		s.queue[0]?.();
		expect(s.term.resize).toHaveBeenCalledWith(100, 30);
	});

	it("an equal grid is a no-op", () => {
		const s = setup();
		s.view.onGrid(24, 80);
		s.queue[0]?.();
		expect(s.term.resize).not.toHaveBeenCalled();
	});

	it("ignores an unusable grid but still marks frames", () => {
		const s = setup();
		s.view.onGrid(0, 80);
		s.view.onGrid(24, 1);
		expect(s.queue).toHaveLength(0);
		expect(s.view.isFrames()).toBe(true);
	});

	it("survives a throwing resize", () => {
		const s = setup();
		s.term.resize.mockImplementationOnce(() => {
			throw new Error("disposed");
		});
		s.view.onGrid(30, 100);
		expect(() => s.queue[0]?.()).not.toThrow();
		s.view.onGrid(31, 100);
		s.queue[1]?.();
		expect(s.term.resize).toHaveBeenLastCalledWith(100, 31);
	});

	it("proposals never resize the terminal and coalesce into one send", () => {
		const s = setup();
		s.view.markFrames();
		s.setProposed({ rows: 30, cols: 100 });
		s.view.proposeSize();
		s.advance(40);
		s.setProposed({ rows: 31, cols: 101 });
		s.view.proposeSize();
		s.advance(79);
		expect(s.sendResize).not.toHaveBeenCalled();
		s.advance(1);
		expect(s.sendResize).toHaveBeenCalledTimes(1);
		expect(s.sendResize).toHaveBeenCalledWith(31, 101);
		expect(s.term.resize).not.toHaveBeenCalled();
	});

	it("drops a proposal equal to the last sent", () => {
		const s = setup();
		s.view.markFrames();
		s.setProposed({ rows: 30, cols: 100 });
		s.view.proposeSize();
		s.advance(80);
		s.view.proposeSize();
		expect(s.pending.size).toBe(0);
		expect(s.sendResize).toHaveBeenCalledTimes(1);
	});

	it("before noteAttachSize, a proposal equal to the creation size is still sent", () => {
		const s = setup();
		s.view.markFrames();
		s.view.proposeSize(); // 24x80, equal to the creation size
		s.advance(80);
		expect(s.sendResize).toHaveBeenCalledWith(24, 80);
	});

	it("noteAttachSize makes an equal proposal a no-op and a different one sent", () => {
		const s = setup();
		s.view.markFrames();
		s.view.noteAttachSize(24, 80);
		s.view.proposeSize();
		expect(s.pending.size).toBe(0);
		s.view.noteAttachSize(20, 70);
		s.view.proposeSize();
		s.advance(80);
		expect(s.sendResize).toHaveBeenCalledWith(24, 80);
	});

	it("a proposal whose send returned false is sent again with the same size", () => {
		const s = setup();
		s.view.markFrames();
		s.sendResize.mockReturnValueOnce(false);
		s.setProposed({ rows: 30, cols: 100 });
		s.view.proposeSize();
		s.advance(80);
		s.view.proposeSize();
		s.advance(80);
		expect(s.sendResize).toHaveBeenCalledTimes(2);
		s.view.proposeSize();
		expect(s.pending.size).toBe(0);
	});

	it("re-reads at fire time and skips when it went back to the last sent", () => {
		const s = setup();
		s.view.markFrames();
		s.view.noteAttachSize(24, 80);
		s.setProposed({ rows: 30, cols: 100 });
		s.view.proposeSize();
		s.setProposed({ rows: 24, cols: 80 });
		s.advance(80);
		expect(s.sendResize).not.toHaveBeenCalled();
	});

	it("does nothing in raw mode", () => {
		const s = setup();
		s.setProposed({ rows: 30, cols: 100 });
		s.view.proposeSize();
		s.view.requestRedraw();
		expect(s.pending.size).toBe(0);
		expect(s.requestRedraw).not.toHaveBeenCalled();
		expect(s.view.isFrames()).toBe(false);
	});

	it("requests a redraw in frames mode", () => {
		const s = setup();
		s.view.markFrames();
		s.view.requestRedraw();
		expect(s.requestRedraw).toHaveBeenCalledOnce();
	});

	it("dispose clears the timer and silences everything", () => {
		const s = setup();
		s.view.markFrames();
		s.setProposed({ rows: 30, cols: 100 });
		s.view.proposeSize();
		s.view.dispose();
		expect(s.pending.size).toBe(0);
		s.view.onGrid(40, 120);
		s.view.proposeSize();
		s.view.requestRedraw();
		expect(s.queue).toHaveLength(0);
		expect(s.pending.size).toBe(0);
		expect(s.requestRedraw).not.toHaveBeenCalled();
	});
});

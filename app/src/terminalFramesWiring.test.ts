import { describe, expect, it, vi } from "vitest";
import { afterEnsure, createViewFrames, withAttachId } from "./terminalFramesWiring.ts";

const setup = () => {
	const term = { rows: 24, cols: 80, resize: vi.fn() };
	const invoke = vi.fn();
	const ptyIdRef = { current: null as string | null };
	const attachIdRef = { current: null as number | null };
	const view = createViewFrames({
		term,
		gate: { inOrder: (fn) => fn() },
		propose: () => ({ rows: 30, cols: 100 }),
		ptyIdRef,
		attachIdRef,
		invoke,
	});
	return { term, invoke, ptyIdRef, attachIdRef, view };
};

describe("withAttachId", () => {
	it("adds the id when known and leaves the args alone otherwise", () => {
		expect(withAttachId({ id: "p", data: "x" }, 3)).toEqual({ id: "p", data: "x", attachId: 3 });
		expect(withAttachId({ id: "p", data: "x" }, 0)).toEqual({ id: "p", data: "x", attachId: 0 });
		for (const none of [null, undefined]) {
			const out = withAttachId({ id: "p", data: "x" }, none);
			expect(out).toEqual({ id: "p", data: "x" });
			expect("attachId" in out).toBe(false);
		}
	});
});

describe("afterEnsure", () => {
	const stub = () => {
		let frames = false;
		return {
			markFrames: () => {
				frames = true;
			},
			isFrames: () => frames,
		};
	};

	it("raw mode: early reply on a re-attach, repaint on a fresh spawn", () => {
		expect(afterEnsure(stub(), { terminalMode: "raw", started: false }, ["a", "b"])).toEqual({
			earlyReply: null,
			repaint: true,
		});
		expect(afterEnsure(stub(), { started: true }, ["a", "b"])).toEqual({
			earlyReply: "ab",
			repaint: false,
		});
		expect(afterEnsure(stub(), { started: true }, [])).toEqual({
			earlyReply: null,
			repaint: false,
		});
	});

	it("frames by terminalMode: no early reply and no repaint", () => {
		for (const started of [true, false]) {
			expect(afterEnsure(stub(), { terminalMode: "frames", started }, ["a"])).toEqual({
				earlyReply: null,
				repaint: false,
			});
		}
	});

	it("frames by a grid event seen before the ensure resolved", () => {
		const { view } = setup();
		view.onGrid(24, 80);
		expect(afterEnsure(view, { started: false }, ["a"])).toEqual({
			earlyReply: null,
			repaint: false,
		});
		expect(afterEnsure(view, { started: true }, ["a"]).earlyReply).toBeNull();
	});
});

describe("createViewFrames", () => {
	it("sendResize returns false without ids and true with them", () => {
		vi.useFakeTimers();
		const { invoke, ptyIdRef, attachIdRef, view } = setup();
		view.markFrames();
		view.proposeSize();
		vi.advanceTimersByTime(500);
		expect(invoke).not.toHaveBeenCalled();
		ptyIdRef.current = "p";
		attachIdRef.current = 7;
		view.proposeSize(); // the lost proposal is sent again
		vi.advanceTimersByTime(500);
		expect(invoke).toHaveBeenCalledWith("pty_resize", {
			id: "p",
			rows: 30,
			cols: 100,
			attachId: 7,
		});
		vi.useRealTimers();
	});

	it("sendResize and requestRedraw do nothing without a pty id or attach id", () => {
		vi.useFakeTimers();
		const { invoke, ptyIdRef, attachIdRef, view } = setup();
		view.markFrames();
		view.requestRedraw();
		view.proposeSize();
		vi.advanceTimersByTime(500);
		ptyIdRef.current = "p";
		view.requestRedraw();
		expect(invoke).not.toHaveBeenCalled();
		attachIdRef.current = 7;
		ptyIdRef.current = null;
		view.requestRedraw();
		expect(invoke).not.toHaveBeenCalled();
		vi.useRealTimers();
	});

	it("carries the attach id on the resize and the redraw request", () => {
		vi.useFakeTimers();
		const { invoke, ptyIdRef, attachIdRef, view } = setup();
		ptyIdRef.current = "p";
		attachIdRef.current = 7;
		view.markFrames();
		view.requestRedraw();
		expect(invoke).toHaveBeenCalledWith("pty_request_redraw", { id: "p", attachId: 7 });
		view.proposeSize();
		vi.advanceTimersByTime(500);
		expect(invoke).toHaveBeenCalledWith("pty_resize", {
			id: "p",
			rows: 30,
			cols: 100,
			attachId: 7,
		});
		vi.useRealTimers();
	});

	it("is inert in raw mode", () => {
		const { invoke, ptyIdRef, attachIdRef, view } = setup();
		ptyIdRef.current = "p";
		attachIdRef.current = 7;
		view.requestRedraw();
		view.proposeSize();
		expect(invoke).not.toHaveBeenCalled();
	});
});

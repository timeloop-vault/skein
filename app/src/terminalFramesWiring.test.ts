import { describe, expect, it, vi } from "vitest";
import { asDaemonId } from "./daemonKeys.ts";
import { createViewFrames, withAttachId } from "./terminalFramesWiring.ts";

const setup = () => {
	const term = { rows: 24, cols: 80, resize: vi.fn() };
	const invoke = vi.fn();
	const ptyIdRef = { current: null as string | null };
	const attachIdRef = { current: null as number | null };
	const view = createViewFrames({
		term,
		daemon: asDaemonId("daemon-b"),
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

describe("createViewFrames", () => {
	it("sendResize returns false without ids and true with them", () => {
		vi.useFakeTimers();
		const { invoke, ptyIdRef, attachIdRef, view } = setup();
		view.proposeSize();
		vi.advanceTimersByTime(500);
		expect(invoke).not.toHaveBeenCalled();
		ptyIdRef.current = "p";
		attachIdRef.current = 7;
		view.proposeSize(); // the lost proposal is sent again
		vi.advanceTimersByTime(500);
		expect(invoke).toHaveBeenCalledWith("pty_resize", {
			daemon: "daemon-b",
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
		expect(view.canRedraw()).toBe(false);
		expect(view.requestRedraw()).toBe(false);
		view.proposeSize();
		vi.advanceTimersByTime(500);
		ptyIdRef.current = "p";
		expect(view.requestRedraw()).toBe(false);
		expect(invoke).not.toHaveBeenCalled();
		attachIdRef.current = 7;
		ptyIdRef.current = null;
		expect(view.canRedraw()).toBe(false);
		expect(view.requestRedraw()).toBe(false);
		expect(invoke).not.toHaveBeenCalled();
		vi.useRealTimers();
	});

	it("carries the attach id on the resize and the redraw request", () => {
		vi.useFakeTimers();
		const { invoke, ptyIdRef, attachIdRef, view } = setup();
		ptyIdRef.current = "p";
		attachIdRef.current = 7;
		expect(view.canRedraw()).toBe(true);
		expect(view.requestRedraw()).toBe(true);
		expect(invoke).toHaveBeenCalledWith("pty_request_redraw", {
			daemon: "daemon-b",
			id: "p",
			attachId: 7,
		});
		view.proposeSize();
		vi.advanceTimersByTime(500);
		expect(invoke).toHaveBeenCalledWith("pty_resize", {
			daemon: "daemon-b",
			id: "p",
			rows: 30,
			cols: 100,
			attachId: 7,
		});
		vi.useRealTimers();
	});
});

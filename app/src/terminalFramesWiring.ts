// The glue between the terminal view and the frame view (#808), pulled out of
// useTerminalSpawn.ts: building the frame view over the Tauri commands, the
// attach id on every PTY command, and what changes after an ensure in frames
// mode. Tauri and the terminal are injected, so it runs in node.

import {
	createFrameView,
	type FrameSize,
	type FrameTerm,
	type FrameView,
} from "./terminalFrames.ts";
import type { OutputGate } from "./terminalOutputGate.ts";

export type InvokeFn = (cmd: string, args: Record<string, unknown>) => unknown;

/** The args of a PTY command with the attach id, which the daemon needs to tell
 *  viewers apart in frames mode (and ignores for a raw PTY). The key is left
 *  out, never sent as null, while the id is unknown. */
export function withAttachId<T extends object>(
	args: T,
	attachId: number | null | undefined,
): T | (T & { attachId: number }) {
	return typeof attachId === "number" ? { ...args, attachId } : args;
}

export interface FrameViewWiring {
	term: FrameTerm;
	gate: Pick<OutputGate, "inOrder">;
	/** The size the pane would fit (`proposeFit`). */
	propose(): FrameSize | null;
	ptyIdRef: { current: string | null };
	attachIdRef: { current: number | null };
	invoke: InvokeFn;
}

/** One frame view per mount; its commands do nothing until the PTY id and the
 *  attach id are both known. */
export function createViewFrames(w: FrameViewWiring): FrameView {
	const ids = () => {
		const id = w.ptyIdRef.current;
		const attachId = w.attachIdRef.current;
		return id !== null && attachId !== null ? { id, attachId } : null;
	};
	return createFrameView({
		term: w.term,
		gate: w.gate,
		propose: w.propose,
		sendResize(rows, cols) {
			const at = ids();
			if (!at) return false;
			void w.invoke("pty_resize", { id: at.id, rows, cols, attachId: at.attachId });
			return true;
		},
		requestRedraw() {
			const at = ids();
			if (at) void w.invoke("pty_request_redraw", at);
		},
	});
}

/** After the ensure call resolves: marks frames from `terminalMode`, then says
 *  what a live attach still does. In frames mode the daemon's engine answers
 *  the terminal's queries and the attach's first frame is the repaint, so
 *  neither the early cursor reply nor the one-row repaint is wanted. */
export function afterEnsure(
	view: Pick<FrameView, "markFrames" | "isFrames">,
	result: { terminalMode?: "raw" | "frames" | undefined; started: boolean },
	buffered: string[],
): { earlyReply: string | null; repaint: boolean } {
	if (result.terminalMode === "frames") view.markFrames();
	const frames = view.isFrames();
	return {
		// On a re-attach the buffered cursor reply is not for the running process.
		earlyReply: !frames && result.started && buffered.length > 0 ? buffered.join("") : null,
		repaint: !frames && !result.started,
	};
}

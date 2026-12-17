// The glue between the terminal view and the frame view (#808), pulled out of
// useTerminalSpawn.ts: building the frame view over the Tauri commands and the
// attach id on every PTY command. Tauri and the terminal are injected, so it
// runs in node.

import type { DaemonId } from "./daemonKeys.ts";
import {
	createFrameView,
	type FrameSize,
	type FrameTerm,
	type FrameView,
} from "./terminalFrames.ts";
import type { OutputGate } from "./terminalOutputGate.ts";

export type InvokeFn = (cmd: string, args: Record<string, unknown>) => unknown;

/** The args of a PTY command with the attach id, which the daemon needs to tell
 *  viewers apart. The key is left
 *  out, never sent as null, while the id is unknown. */
export function withAttachId<T extends object>(
	args: T,
	attachId: number | null | undefined,
): T | (T & { attachId: number }) {
	return typeof attachId === "number" ? { ...args, attachId } : args;
}

export interface FrameViewWiring {
	term: FrameTerm;
	/** The daemon the PTY lives on (#986). */
	daemon: DaemonId;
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
			void w.invoke("pty_resize", {
				daemon: w.daemon,
				id: at.id,
				rows,
				cols,
				attachId: at.attachId,
			});
			return true;
		},
		canRedraw: () => ids() !== null,
		requestRedraw() {
			const at = ids();
			if (!at) return false;
			void w.invoke("pty_request_redraw", { daemon: w.daemon, ...at });
			return true;
		},
	});
}

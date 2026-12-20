import type { ILink } from "@xterm/xterm";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import { localDaemonStore } from "./localDaemon.ts";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { setArgvFailureSink } from "./argvFailure.ts";
import { setOpenInFilesHandler } from "./filesControl.ts";
import { REMOTE_PATH_NOTICE } from "./pathClick.ts";
import { pathLinkProvider } from "./terminalPathLinks.ts";

const TEXT = "see /r/shot.png";
const line = {
	isWrapped: false,
	length: TEXT.length,
	getCell: (x: number) => ({ getWidth: () => 1, getChars: () => TEXT[x] ?? "" }),
};
const term = {
	buffer: { active: { getLine: (y: number) => (y === 0 ? line : undefined) } },
} as never;

describe("pathLinkProvider (#991)", () => {
	beforeEach(() => {
		invoke.mockReset();
		setOpenInFilesHandler(null);
		setArgvFailureSink(null);
	});

	it("passes the room's daemon to resolve_terminal_paths", async () => {
		invoke.mockResolvedValue([]);
		const key = roomKey(asDaemonId("d-remote"), "r1");
		const p = pathLinkProvider(term, "/r", false, key);
		await new Promise<void>((res) => p.provideLinks(1, () => res()));
		const call = invoke.mock.calls.find((c) => c[0] === "resolve_terminal_paths");
		expect(call?.[1]).toMatchObject({ daemon: "d-remote", cwd: "/r" });
	});

	it("local id unknown: a local_only refusal from open_terminal_path shows the notice once", async () => {
		// The local id is a write-once singleton: this test must run before any
		// test that notes one.
		expect(localDaemonStore.get()).toBeNull();
		const sink = vi.fn();
		setArgvFailureSink(sink);
		invoke.mockImplementation(async (cmd: string) => {
			if (cmd === "resolve_terminal_paths") return ["/r/shot.png"];
			throw "local_only: this path is on another host";
		});
		const key = roomKey(asDaemonId("d-remote"), "r1");
		const p = pathLinkProvider(term, "/r", false, key);
		const links = await new Promise<ILink[] | undefined>((res) => p.provideLinks(1, res));
		links?.[0]?.activate(
			{ ctrlKey: true, metaKey: false, shiftKey: false, preventDefault() {} } as MouseEvent,
			"",
		);
		await new Promise((r) => setTimeout(r, 0));
		expect(invoke.mock.calls.some((c) => c[0] === "open_terminal_path")).toBe(true);
		expect(sink).toHaveBeenCalledTimes(1);
		expect(sink).toHaveBeenCalledWith(expect.objectContaining({ message: REMOTE_PATH_NOTICE }));
	});

	it("a remote click never calls open_terminal_path and shows the notice", async () => {
		localDaemonStore.note("d-local"); // after the unknown-id test above
		const sink = vi.fn();
		setArgvFailureSink(sink);
		invoke.mockImplementation(async (cmd: string) =>
			cmd === "resolve_terminal_paths" ? ["/r/shot.png"] : null,
		);
		const key = roomKey(asDaemonId("d-remote"), "r1");
		const p = pathLinkProvider(term, "/r", false, key);
		const links = await new Promise<ILink[] | undefined>((res) => p.provideLinks(1, res));
		links?.[0]?.activate(
			{ ctrlKey: true, metaKey: false, shiftKey: false, preventDefault() {} } as MouseEvent,
			"",
		);
		await new Promise((r) => setTimeout(r, 0));
		expect(invoke.mock.calls.some((c) => c[0] === "open_terminal_path")).toBe(false);
		expect(sink).toHaveBeenCalledWith(expect.objectContaining({ message: REMOTE_PATH_NOTICE }));
	});
});

import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { invoke } from "@tauri-apps/api/core";
import { asDaemonId, type DaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { type PostExitShellDeps, startPostExitShell } from "./postExitShell.ts";

const LOCAL = asDaemonId("d-local");
const REMOTE = asDaemonId("d-remote");
const R = (daemon: DaemonId) => roomKey(daemon, "r1");
const H = (daemon: DaemonId) => harnessKey(daemon, "h1");
const gen0 = () => 0;

function deps(shells: Record<string, unknown>) {
	const lookup = vi.fn(async (daemon: DaemonId) => shells[daemon]);
	const start = vi.fn<PostExitShellDeps["start"]>(async () => {});
	return { lookup, start };
}

/** A lookup the test settles by hand. */
function pending() {
	let resolve: (argv: unknown) => void = () => {};
	const lookup = vi.fn(
		() =>
			new Promise<unknown>((res) => {
				resolve = res;
			}),
	);
	const start = vi.fn<PostExitShellDeps["start"]>(async () => {});
	return { lookup, start, resolve: (argv: unknown) => resolve(argv) };
}

describe.each([
	["a Windows client, a Linux host", ["pwsh.exe"], ["/bin/bash"]],
	["a unix client, a Windows host", ["/bin/zsh"], ["pwsh.exe"]],
])("startPostExitShell with %s", (_name, localShell, remoteShell) => {
	const shells = { [LOCAL]: localShell, [REMOTE]: remoteShell };

	it("starts the host's shell in a remote room, asking only that daemon", async () => {
		const d = deps(shells);
		await expect(startPostExitShell(R(REMOTE), H(REMOTE), gen0, d)).resolves.toEqual({
			status: "started",
		});
		expect(d.lookup.mock.calls).toEqual([[REMOTE]]);
		expect(d.start.mock.calls).toEqual([[R(REMOTE), H(REMOTE), remoteShell]]);
	});

	it("starts the local shell in a local room", async () => {
		const d = deps(shells);
		await startPostExitShell(R(LOCAL), H(LOCAL), gen0, d);
		expect(d.lookup.mock.calls).toEqual([[LOCAL]]);
		expect(d.start.mock.calls).toEqual([[R(LOCAL), H(LOCAL), localShell]]);
	});
});

describe("startPostExitShell", () => {
	it("names the room's daemon in both real commands", async () => {
		const mock = vi.mocked(invoke);
		mock.mockImplementation(async (cmd) =>
			cmd === "default_shell" ? ["/bin/bash"] : { refused: [], revisions: [] },
		);
		await expect(startPostExitShell(R(REMOTE), H(REMOTE), gen0)).resolves.toEqual({
			status: "started",
		});
		expect(mock.mock.calls).toEqual([
			["default_shell", { daemon: REMOTE }],
			[
				"rooms_execute",
				expect.objectContaining({
					daemon: REMOTE,
					commands: [{ type: "startShell", roomId: "r1", harnessId: "h1", argv: ["/bin/bash"] }],
				}),
			],
		]);
	});

	it("asks again on every press, so a changed setting applies", async () => {
		const shells: Record<string, unknown> = { [LOCAL]: ["bash"] };
		const d = deps(shells);
		await startPostExitShell(R(LOCAL), H(LOCAL), gen0, d);
		shells[LOCAL] = ["fish"];
		await startPostExitShell(R(LOCAL), H(LOCAL), gen0, d);
		expect(d.start.mock.calls.map((c) => c[2])).toEqual([["bash"], ["fish"]]);
	});

	it("sends nothing while the lookup is pending and ignores a second press", async () => {
		const d = pending();
		const first = startPostExitShell(R(LOCAL), H(LOCAL), gen0, d);
		await expect(startPostExitShell(R(LOCAL), H(LOCAL), gen0, d)).resolves.toEqual({
			status: "ignored",
		});
		expect(d.lookup).toHaveBeenCalledTimes(1);
		expect(d.start).not.toHaveBeenCalled();
		d.resolve(["bash"]);
		await expect(first).resolves.toEqual({ status: "started" });
		expect(d.start).toHaveBeenCalledTimes(1);
	});

	it.each([
		[
			"rejected",
			async () => {
				throw new Error("offline");
			},
		],
		["empty", async () => []],
		["not an array", async () => undefined],
	])("reports a %s lookup, sends nothing, and the next press works", async (_name, bad) => {
		const d = deps({ [REMOTE]: ["/bin/bash"] });
		d.lookup.mockImplementationOnce(bad);
		const result = await startPostExitShell(R(REMOTE), H(REMOTE), gen0, d);
		expect(result.status).toBe("failed");
		expect(d.start).not.toHaveBeenCalled();
		expect(d.lookup.mock.calls).toEqual([[REMOTE]]);
		await expect(startPostExitShell(R(REMOTE), H(REMOTE), gen0, d)).resolves.toEqual({
			status: "started",
		});
	});

	it.each([
		["restarted", 1],
		["closed", null],
	])("sends nothing when the harness was %s during the lookup", async (_name, after) => {
		const d = pending();
		let gen: number | null = 0;
		const result = startPostExitShell(R(LOCAL), H(LOCAL), () => gen, d);
		gen = after;
		d.resolve(["bash"]);
		await expect(result).resolves.toEqual({ status: "ignored" });
		expect(d.start).not.toHaveBeenCalled();
	});

	it("reports the daemon's refusal", async () => {
		const d = deps({ [LOCAL]: ["bash"] });
		d.start.mockRejectedValueOnce(new Error("startShell: absent"));
		await expect(startPostExitShell(R(LOCAL), H(LOCAL), gen0, d)).resolves.toEqual({
			status: "failed",
			reason: "start shell refused: startShell: absent",
		});
	});
});

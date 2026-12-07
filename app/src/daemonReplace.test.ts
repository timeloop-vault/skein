import { describe, expect, it, vi } from "vitest";
import {
	installWithDaemonStop,
	RESTART_UNKNOWN_BODY,
	type ReplaceDeps,
	restartMismatchedDaemon,
} from "./daemonReplace.ts";
import {
	type DaemonStatus,
	RESTART_TIMEOUT_MS,
	STATUS_TIMEOUT_MS,
	STOP_TIMEOUT_MS,
} from "./quitDaemon.ts";

const h = (n: number) => ({
	harnessId: `h${n}`,
	roomId: `r${n}`,
	roomName: `Room ${n}`,
	harnessName: `Claude ${n}`,
	kind: "claude",
});
const status = (n: number): DaemonStatus => ({
	pid: 1,
	running: Array.from({ length: n }, (_, i) => h(i + 1)),
});

/** A timer that fires only for `ms`; every other bound never elapses. */
const onlyTimer = (ms: number) =>
	vi.fn((asked: number) => (asked === ms ? Promise.resolve() : new Promise<void>(() => {})));

function deps(over: Partial<ReplaceDeps> = {}): ReplaceDeps {
	return {
		status: vi.fn().mockResolvedValue(status(0)),
		stop: vi.fn().mockResolvedValue(undefined),
		start: vi.fn().mockResolvedValue(undefined),
		restart: vi.fn().mockResolvedValue(undefined),
		confirm: vi.fn().mockResolvedValue(true),
		delay: vi.fn(() => new Promise<void>(() => {})),
		log: vi.fn(),
		...over,
	};
}

describe("installWithDaemonStop", () => {
	it("no harnesses: no confirm, stop with reason update, then install", async () => {
		const d = deps();
		const order: string[] = [];
		(d.stop as ReturnType<typeof vi.fn>).mockImplementation(async () => order.push("stop"));
		const install = vi.fn(async () => {
			order.push("install");
		});
		expect(await installWithDaemonStop(d, install)).toBe(true);
		expect(d.confirm).not.toHaveBeenCalled();
		expect(d.stop).toHaveBeenCalledWith("update");
		expect(order).toEqual(["stop", "install"]);
	});

	it("N harnesses: confirms with the list, then stops and installs", async () => {
		const d = deps({ status: vi.fn().mockResolvedValue(status(2)) });
		const install = vi.fn().mockResolvedValue(undefined);
		expect(await installWithDaemonStop(d, install)).toBe(true);
		expect(d.confirm).toHaveBeenCalledWith({
			title: "Install the update and restart 2 harnesses?",
			message:
				"They stop for the install and resume when Skein starts again.\n\nRoom 1 · Claude 1\nRoom 2 · Claude 2",
			confirmLabel: "Install",
			cancelLabel: "Cancel",
		});
		expect(d.stop).toHaveBeenCalledWith("update");
		expect(install).toHaveBeenCalledTimes(1);
	});

	it("singular title for one harness", async () => {
		const d = deps({ status: vi.fn().mockResolvedValue(status(1)) });
		await installWithDaemonStop(d, vi.fn().mockResolvedValue(undefined));
		expect(vi.mocked(d.confirm).mock.calls[0]?.[0].title).toBe(
			"Install the update and restart 1 harness?",
		);
	});

	it("cancel: nothing stopped, nothing installed", async () => {
		const d = deps({
			status: vi.fn().mockResolvedValue(status(1)),
			confirm: vi.fn().mockResolvedValue(false),
		});
		const install = vi.fn();
		expect(await installWithDaemonStop(d, install)).toBe(false);
		expect(d.stop).not.toHaveBeenCalled();
		expect(install).not.toHaveBeenCalled();
	});

	it("status rejects: no confirm, still stops, still installs", async () => {
		const d = deps({ status: vi.fn().mockRejectedValue("not connected") });
		const install = vi.fn().mockResolvedValue(undefined);
		expect(await installWithDaemonStop(d, install)).toBe(true);
		expect(d.confirm).not.toHaveBeenCalled();
		expect(d.stop).toHaveBeenCalledWith("update");
		expect(install).toHaveBeenCalled();
	});

	it("status never settles: no confirm, still stops, still installs", async () => {
		const d = deps({
			status: vi.fn(() => new Promise<DaemonStatus>(() => {})),
			delay: onlyTimer(STATUS_TIMEOUT_MS),
		});
		const install = vi.fn().mockResolvedValue(undefined);
		expect(await installWithDaemonStop(d, install)).toBe(true);
		expect(d.delay).toHaveBeenCalledWith(STATUS_TIMEOUT_MS);
		expect(d.confirm).not.toHaveBeenCalled();
		expect(d.stop).toHaveBeenCalledWith("update");
		expect(install).toHaveBeenCalled();
	});

	it("stop rejects: logged, install goes on", async () => {
		const d = deps({ stop: vi.fn().mockRejectedValue("boom") });
		const install = vi.fn().mockResolvedValue(undefined);
		expect(await installWithDaemonStop(d, install)).toBe(true);
		expect(d.log).toHaveBeenCalled();
		expect(install).toHaveBeenCalled();
	});

	it("stop times out: logged, install goes on", async () => {
		const d = deps({
			stop: vi.fn(() => new Promise(() => {})),
			delay: vi.fn().mockResolvedValue(undefined),
		});
		const install = vi.fn().mockResolvedValue(undefined);
		expect(await installWithDaemonStop(d, install)).toBe(true);
		expect(d.delay).toHaveBeenCalledWith(STOP_TIMEOUT_MS);
		expect(d.log).toHaveBeenCalledWith("daemon_stop took too long; installing anyway");
		expect(install).toHaveBeenCalled();
	});

	it("install throws: daemon_start is called and the error rethrown", async () => {
		const d = deps();
		const err = new Error("installer failed");
		await expect(installWithDaemonStop(d, () => Promise.reject(err))).rejects.toBe(err);
		expect(d.start).toHaveBeenCalledTimes(1);
	});

	it("install throws and start fails too: still the install error", async () => {
		const d = deps({ start: vi.fn().mockRejectedValue("no start") });
		const err = new Error("installer failed");
		await expect(installWithDaemonStop(d, () => Promise.reject(err))).rejects.toBe(err);
	});
});

describe("restartMismatchedDaemon", () => {
	const v = { daemon: "0.2.1", app: "0.2.2" };

	it("with running harnesses: confirm names versions and list, then restarts", async () => {
		const d = deps({ status: vi.fn().mockResolvedValue(status(2)) });
		expect(await restartMismatchedDaemon(d, v)).toBe(true);
		expect(d.confirm).toHaveBeenCalledWith({
			title: "Restart the Skein daemon and 2 harnesses?",
			message:
				"The running daemon is version 0.2.1; this app is 0.2.2. The harnesses stop and resume with the new daemon.\n\nRoom 1 · Claude 1\nRoom 2 · Claude 2",
			confirmLabel: "Restart",
			cancelLabel: "Cancel",
		});
		expect(d.restart).toHaveBeenCalledTimes(1);
	});

	it("cancel: no restart", async () => {
		const d = deps({
			status: vi.fn().mockResolvedValue(status(1)),
			confirm: vi.fn().mockResolvedValue(false),
		});
		expect(await restartMismatchedDaemon(d, v)).toBe(false);
		expect(d.restart).not.toHaveBeenCalled();
	});

	it("status rejects: confirms without a list", async () => {
		const d = deps({ status: vi.fn().mockRejectedValue("protocol mismatch") });
		expect(await restartMismatchedDaemon(d, v)).toBe(true);
		expect(d.confirm).toHaveBeenCalledWith({
			title: "Restart the Skein daemon?",
			message: RESTART_UNKNOWN_BODY,
			confirmLabel: "Restart",
			cancelLabel: "Cancel",
		});
		expect(d.restart).toHaveBeenCalled();
	});

	it("status answers with nothing running: restarts without a confirm", async () => {
		const d = deps();
		expect(await restartMismatchedDaemon(d, v)).toBe(true);
		expect(d.confirm).not.toHaveBeenCalled();
		expect(d.restart).toHaveBeenCalled();
	});

	it("status never settles: confirms without a list", async () => {
		const d = deps({
			status: vi.fn(() => new Promise<DaemonStatus>(() => {})),
			delay: onlyTimer(STATUS_TIMEOUT_MS),
		});
		expect(await restartMismatchedDaemon(d, v)).toBe(true);
		expect(d.delay).toHaveBeenCalledWith(STATUS_TIMEOUT_MS);
		expect(d.confirm).toHaveBeenCalledWith({
			title: "Restart the Skein daemon?",
			message: RESTART_UNKNOWN_BODY,
			confirmLabel: "Restart",
			cancelLabel: "Cancel",
		});
		expect(d.restart).toHaveBeenCalled();
	});

	it("restart never settles: stops waiting after the bound and logs", async () => {
		const d = deps({
			restart: vi.fn(() => new Promise(() => {})),
			delay: onlyTimer(RESTART_TIMEOUT_MS),
		});
		expect(await restartMismatchedDaemon(d, v)).toBe(true);
		expect(d.delay).toHaveBeenCalledWith(RESTART_TIMEOUT_MS);
		expect(d.log).toHaveBeenCalledWith("daemon_restart took too long; no longer waiting");
	});

	it("a failing restart rejects", async () => {
		const d = deps({ restart: vi.fn().mockRejectedValue(new Error("x")) });
		await expect(restartMismatchedDaemon(d, v)).rejects.toThrow("x");
	});
});

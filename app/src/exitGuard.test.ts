import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { hk } from "./phaseTestSupport.ts";

const invokeMock = vi.hoisted(() => vi.fn());
const confirmMock = vi.hoisted(() => vi.fn());
const flushRoomsMock = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));
const flushPerfMock = vi.hoisted(() => vi.fn());
vi.mock("./roomsFlush.ts", () => ({ flushRoomsBounded: flushRoomsMock }));
vi.mock("./perfTelemetry.ts", () => ({ flushPerfSummary: flushPerfMock }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("./confirmDialog.ts", () => ({ confirmDialog: confirmMock }));

import { confirmDiscardUnsaved, installUpdate, restartApp } from "./exitGuard.ts";
import { filesRegistry } from "./filesRegistry.ts";

let unregister: (() => void) | undefined;
const dirty = (...names: string[]) => {
	unregister = filesRegistry.register(hk("h-files"), { dirtyNames: () => names });
};

beforeEach(() => {
	invokeMock.mockReset().mockResolvedValue(undefined);
	confirmMock.mockReset();
	flushRoomsMock.mockClear();
	flushPerfMock.mockClear();
});
afterEach(() => unregister?.());

describe("restartApp (#692)", () => {
	it("restarts without asking when nothing is unsaved", async () => {
		expect(await restartApp()).toBe(true);
		expect(confirmMock).not.toHaveBeenCalled();
		expect(invokeMock).toHaveBeenCalledWith("app_restart");
	});

	it("keeps Skein running when the user cancels the unsaved-files prompt", async () => {
		dirty("a.ts");
		confirmMock.mockResolvedValue(false);
		expect(await restartApp()).toBe(false);
		expect(invokeMock).not.toHaveBeenCalled();
	});

	it("restarts once the user accepts discarding, and says restart, not quit", async () => {
		dirty("a.ts", "b.ts");
		confirmMock.mockResolvedValue(true);
		expect(await restartApp()).toBe(true);
		expect(confirmMock).toHaveBeenCalledWith(
			expect.objectContaining({
				confirmLabel: "Restart anyway",
				message: "2 unsaved files (a.ts, b.ts) will be discarded. Restart anyway?",
			}),
		);
		expect(invokeMock).toHaveBeenCalledWith("app_restart");
	});

	it("fails closed: a prompt that cannot be shown restarts nothing", async () => {
		dirty("a.ts");
		confirmMock.mockRejectedValue(new Error("no dialog host"));
		await expect(restartApp()).rejects.toThrow("no dialog host");
		expect(invokeMock).not.toHaveBeenCalled();
	});
});

describe("installUpdate (#698)", () => {
	it("installs without asking when nothing is unsaved", async () => {
		const install = vi.fn().mockResolvedValue(undefined);
		expect(await installUpdate({ install })).toBe(true);
		expect(confirmMock).not.toHaveBeenCalled();
		expect(install).toHaveBeenCalledTimes(1);
		expect(flushRoomsMock).toHaveBeenCalled();
		expect(flushPerfMock).toHaveBeenCalledWith("shutdown");
	});

	it("does not install when the user cancels, and says install", async () => {
		dirty("a.ts");
		confirmMock.mockResolvedValue(false);
		const install = vi.fn();
		expect(await installUpdate({ install })).toBe(false);
		expect(confirmMock).toHaveBeenCalledWith(
			expect.objectContaining({ confirmLabel: "Install anyway" }),
		);
		expect(install).not.toHaveBeenCalled();
	});

	it("fails closed: a prompt that cannot be shown installs nothing", async () => {
		dirty("a.ts");
		confirmMock.mockRejectedValue(new Error("no dialog host"));
		const install = vi.fn();
		await expect(installUpdate({ install })).rejects.toThrow("no dialog host");
		expect(install).not.toHaveBeenCalled();
	});

	it("stops the daemon for the update before installing", async () => {
		const order: string[] = [];
		invokeMock.mockImplementation(async (cmd: string) => {
			order.push(cmd);
			return cmd === "daemon_status" ? { pid: 1, running: [] } : undefined;
		});
		const install = vi.fn(async () => {
			order.push("install");
		});
		expect(await installUpdate({ install })).toBe(true);
		expect(invokeMock).toHaveBeenCalledWith("daemon_stop", { reason: "update" });
		expect(order).toEqual(["daemon_status", "daemon_stop", "install"]);
	});

	it("restarts the daemon when the install throws", async () => {
		invokeMock.mockResolvedValue({ pid: 1, running: [] });
		const err = new Error("nope");
		await expect(installUpdate({ install: () => Promise.reject(err) })).rejects.toBe(err);
		expect(invokeMock).toHaveBeenCalledWith("daemon_start");
	});
});

describe("confirmDiscardUnsaved", () => {
	it("keeps quit's wording", async () => {
		dirty("a.ts");
		confirmMock.mockResolvedValue(true);
		expect(await confirmDiscardUnsaved("Quit")).toBe(true);
		expect(confirmMock).toHaveBeenCalledWith(
			expect.objectContaining({
				confirmLabel: "Quit anyway",
				message: "1 unsaved file (a.ts) will be discarded. Quit anyway?",
			}),
		);
	});

	it("does not stack a second prompt while one is open", async () => {
		dirty("a.ts");
		let answer: (ok: boolean) => void = () => {};
		confirmMock.mockReturnValue(new Promise<boolean>((resolve) => (answer = resolve)));
		const first = confirmDiscardUnsaved("Quit");
		expect(await confirmDiscardUnsaved("Quit")).toBe(false);
		answer(true);
		expect(await first).toBe(true);
		expect(confirmMock).toHaveBeenCalledTimes(1);
	});
});

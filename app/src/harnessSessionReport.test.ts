import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("./roomsFlush.ts", () => ({ drainRoomsBounded: vi.fn(async () => {}) }));

import { reportHarnessSession } from "./harnessSessionReport.ts";
import { forgetReported, pendingSessionIds } from "./reportedSessions.ts";
import { useHarnessWriteBacks } from "./useHarnessWriteBacks.ts";

beforeEach(() => {
	invokeMock.mockReset();
	invokeMock.mockResolvedValue(true);
});

describe("reportHarnessSession", () => {
	it.each([
		[{ mode: "capture", sessionId: "s1" }],
		[{ mode: "replace", sessionId: "s2" }],
		[{ mode: "clear" }],
	] as const)("invokes harness_session_report with %j", async (report) => {
		await expect(reportHarnessSession("r1", "h1", report)).resolves.toBe(true);
		expect(invokeMock).toHaveBeenCalledWith("harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report,
		});
	});

	it("passes a false answer through", async () => {
		invokeMock.mockResolvedValue(false);
		await expect(reportHarnessSession("r1", "h1", { mode: "clear" })).resolves.toBe(false);
	});
});

// The hook calls no React hooks, so it can be driven as a plain function.
describe("useHarnessWriteBacks", () => {
	it("capture and replace report and never write rooms", () => {
		const wb = useHarnessWriteBacks();
		wb.setHarnessSessionId("r1", "h1", "cap");
		wb.replaceHarnessSessionId("r1", "h1", "rep");
		expect(invokeMock).toHaveBeenNthCalledWith(1, "harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report: { mode: "capture", sessionId: "cap" },
		});
		expect(invokeMock).toHaveBeenNthCalledWith(2, "harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report: { mode: "replace", sessionId: "rep" },
		});
	});

	it("setHarnessShellClaim sends one setShellClaim command and no session report (#758)", async () => {
		invokeMock.mockResolvedValue({ refused: [], revisions: [] });
		useHarnessWriteBacks().setHarnessShellClaim("r1", "h1", "sid", 4000);
		await new Promise((r) => setTimeout(r, 0));
		expect(invokeMock).toHaveBeenCalledTimes(1);
		expect(invokeMock).toHaveBeenCalledWith("rooms_execute", {
			clientId: expect.any(String),
			commands: [
				{ type: "setShellClaim", roomId: "r1", harnessId: "h1", sessionId: "sid", port: 4000 },
			],
		});
		forgetReported("h1");
	});

	it("a refused setShellClaim (not_in_shell) is swallowed and logged", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		invokeMock.mockResolvedValue({
			refused: [{ index: 0, reason: "not_in_shell" }],
			revisions: [],
		});
		useHarnessWriteBacks().setHarnessShellClaim("r1", "hn5", "sid");
		useHarnessWriteBacks().clearHarnessShellClaim("r1", "hn5");
		await new Promise((r) => setTimeout(r, 0));
		expect(warn).toHaveBeenCalledTimes(2);
		expect(pendingSessionIds()).not.toContain("sid");
		warn.mockRestore();
	});

	it("notes the id before the daemon answers; true keeps it, false or a rejection drops it", async () => {
		const err = vi.spyOn(console, "error").mockImplementation(() => {});
		const wb = useHarnessWriteBacks();
		const flush = () => new Promise((r) => setTimeout(r, 0));
		try {
			let resolve: (v: boolean) => void = () => {};
			invokeMock.mockReturnValueOnce(new Promise<boolean>((r) => (resolve = r)));
			wb.setHarnessSessionId("r1", "hn1", "cap");
			expect(pendingSessionIds()).toContain("cap");
			resolve(true);
			await flush();
			expect(pendingSessionIds()).toContain("cap");

			invokeMock.mockReturnValueOnce(
				new Promise<boolean>((r) => {
					resolve = r;
				}),
			);
			wb.replaceHarnessSessionId("r1", "hn2", "rep");
			expect(pendingSessionIds()).toContain("rep");
			resolve(false);
			await flush();
			expect(pendingSessionIds()).not.toContain("rep");

			invokeMock.mockRejectedValueOnce(new Error("x"));
			wb.setHarnessSessionId("r1", "hn3", "boom");
			expect(pendingSessionIds()).toContain("boom");
			await flush();
			expect(pendingSessionIds()).not.toContain("boom");
		} finally {
			for (const id of ["hn1", "hn2", "hn3", "hn4"]) forgetReported(id);
			err.mockRestore();
		}
	});

	it("setHarnessShellClaim notes its session id", () => {
		invokeMock.mockReturnValue(new Promise(() => {}));
		useHarnessWriteBacks().setHarnessShellClaim("r1", "hn4", "claimed");
		expect(pendingSessionIds()).toContain("claimed");
		forgetReported("hn4");
	});

	it("a failing report is logged, not thrown", async () => {
		const err = vi.spyOn(console, "error").mockImplementation(() => {});
		invokeMock.mockRejectedValue(new Error("x"));
		useHarnessWriteBacks().setHarnessSessionId("r1", "h1", "s");
		await new Promise((r) => setTimeout(r, 0));
		expect(err).toHaveBeenCalled();
	});
});

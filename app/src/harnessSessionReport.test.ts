import { beforeEach, describe, expect, it, vi } from "vitest";
import { hk } from "./phaseTestSupport.ts";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import { reportHarnessSession } from "./harnessSessionReport.ts";
import { forgetReported, pendingSessionIds } from "./reportedSessions.ts";
import { TEST_DAEMON } from "./testDaemon.ts";
import { useHarnessWriteBacks } from "./useHarnessWriteBacks.ts";

const R = (id: string) => roomKey(TEST_DAEMON, id);
const H = (id: string) => harnessKey(TEST_DAEMON, id);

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
		await expect(reportHarnessSession(R("r1"), H("h1"), report)).resolves.toBe(true);
		expect(invokeMock).toHaveBeenCalledWith("harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report,
			daemon: TEST_DAEMON,
		});
	});

	it("passes a false answer through", async () => {
		invokeMock.mockResolvedValue(false);
		await expect(reportHarnessSession(R("r1"), H("h1"), { mode: "clear" })).resolves.toBe(false);
	});
});

// The hook calls no React hooks, so it can be driven as a plain function.
describe("useHarnessWriteBacks", () => {
	it("capture and replace report and never write rooms", () => {
		const wb = useHarnessWriteBacks();
		wb.setHarnessSessionId(R("r1"), H("h1"), "cap");
		wb.replaceHarnessSessionId(R("r1"), H("h1"), "rep");
		expect(invokeMock).toHaveBeenNthCalledWith(1, "harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report: { mode: "capture", sessionId: "cap" },
			daemon: TEST_DAEMON,
		});
		expect(invokeMock).toHaveBeenNthCalledWith(2, "harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report: { mode: "replace", sessionId: "rep" },
			daemon: TEST_DAEMON,
		});
	});

	it("setHarnessShellClaim sends one setShellClaim command and no session report (#758)", async () => {
		invokeMock.mockResolvedValue({ refused: [], revisions: [] });
		useHarnessWriteBacks().setHarnessShellClaim(R("r1"), H("h1"), "sid", 4000);
		await new Promise((r) => setTimeout(r, 0));
		expect(invokeMock).toHaveBeenCalledTimes(1);
		expect(invokeMock).toHaveBeenCalledWith("rooms_execute", {
			clientId: expect.any(String),
			commands: [
				{ type: "setShellClaim", roomId: "r1", harnessId: "h1", sessionId: "sid", port: 4000 },
			],
			daemon: TEST_DAEMON,
		});
		forgetReported(hk("h1"));
	});

	it("a refused setShellClaim (not_in_shell) is swallowed and logged", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		invokeMock.mockResolvedValue({
			refused: [{ index: 0, reason: "not_in_shell" }],
			revisions: [],
		});
		useHarnessWriteBacks().setHarnessShellClaim(R("r1"), H("hn5"), "sid");
		useHarnessWriteBacks().clearHarnessShellClaim(R("r1"), H("hn5"));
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
			wb.setHarnessSessionId(R("r1"), H("hn1"), "cap");
			expect(pendingSessionIds()).toContain("cap");
			resolve(true);
			await flush();
			expect(pendingSessionIds()).toContain("cap");

			invokeMock.mockReturnValueOnce(
				new Promise<boolean>((r) => {
					resolve = r;
				}),
			);
			wb.replaceHarnessSessionId(R("r1"), H("hn2"), "rep");
			expect(pendingSessionIds()).toContain("rep");
			resolve(false);
			await flush();
			expect(pendingSessionIds()).not.toContain("rep");

			invokeMock.mockRejectedValueOnce(new Error("x"));
			wb.setHarnessSessionId(R("r1"), H("hn3"), "boom");
			expect(pendingSessionIds()).toContain("boom");
			await flush();
			expect(pendingSessionIds()).not.toContain("boom");
		} finally {
			for (const id of ["hn1", "hn2", "hn3", "hn4"]) forgetReported(H(id));
			err.mockRestore();
		}
	});

	it("setHarnessShellClaim notes its session id", () => {
		invokeMock.mockReturnValue(new Promise(() => {}));
		useHarnessWriteBacks().setHarnessShellClaim(R("r1"), H("hn4"), "claimed");
		expect(pendingSessionIds()).toContain("claimed");
		forgetReported(hk("hn4"));
	});

	it("a report for a room on daemon B names B and the bare ids (#986)", async () => {
		const b = asDaemonId("d-b");
		await reportHarnessSession(roomKey(b, "r1"), harnessKey(b, "h1"), { mode: "clear" });
		expect(invokeMock).toHaveBeenCalledWith("harness_session_report", {
			roomId: "r1",
			harnessId: "h1",
			report: { mode: "clear" },
			daemon: "d-b",
		});
	});

	it("a failing report is logged, not thrown", async () => {
		const err = vi.spyOn(console, "error").mockImplementation(() => {});
		invokeMock.mockRejectedValue(new Error("x"));
		useHarnessWriteBacks().setHarnessSessionId(R("r1"), H("h1"), "s");
		await new Promise((r) => setTimeout(r, 0));
		expect(err).toHaveBeenCalled();
	});
});

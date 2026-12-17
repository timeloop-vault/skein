import { describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { asDaemonId } from "./daemonKeys.ts";
import { stillExists } from "./roomsStoreProbe.ts";
import { harnessKeys } from "./testDaemon.ts";
import type { Harness, HarnessKind } from "./types.ts";

const harness = (kind: HarnessKind, over: Partial<Harness> = {}): Harness => ({
	id: `h-${kind}`,
	...harnessKeys(`h-${kind}`),
	kind,
	name: "H",
	status: "idle",
	model: "",
	tokens: "",
	...over,
});

describe("stillExists hermes profile (#627)", () => {
	it("passes the harness profile (null when absent) to the probe", async () => {
		invokeMock.mockResolvedValue(true);
		await stillExists(harness("hermes", { sessionId: "s1", hermesProfile: "skein" }));
		expect(invokeMock).toHaveBeenLastCalledWith("hermes_session_exists", {
			daemon: "d-test",
			id: "s1",
			profile: "skein",
		});
		await stillExists(harness("hermes", { sessionId: "s1" }));
		expect(invokeMock).toHaveBeenLastCalledWith("hermes_session_exists", {
			daemon: "d-test",
			id: "s1",
			profile: null,
		});
	});
});

describe("stillExists: opencode v2 bridge (#679)", () => {
	const v = (major: number) => ({ major, minor: 0, patch: 0 }) as never;
	it("a v2 record probes session_v2 and respects the answer", async () => {
		const h = harness("opencode", { sessionId: "ses_x", opencodeVersion: v(2) });
		invokeMock.mockClear();
		invokeMock.mockResolvedValueOnce(false);
		expect(await stillExists(h)).toBe(false);
		expect(invokeMock).toHaveBeenCalledWith("opencode_session_exists", {
			daemon: "d-test",
			id: "ses_x",
			v2: true,
		});
		invokeMock.mockResolvedValueOnce(true);
		expect(await stillExists(h)).toBe(true);
		invokeMock.mockRejectedValueOnce(new Error("boom"));
		expect(await stillExists(h)).toBe(true);
	});
	it("v1 and unversioned records still probe", async () => {
		for (const h of [
			harness("opencode", { sessionId: "ses_x", opencodeVersion: v(1) }),
			harness("opencode", { sessionId: "ses_x" }),
		]) {
			invokeMock.mockClear();
			invokeMock.mockResolvedValueOnce(false);
			expect(await stillExists(h)).toBe(false);
			expect(invokeMock).toHaveBeenCalledWith("opencode_session_exists", {
				daemon: "d-test",
				id: "ses_x",
			});
		}
	});
});

describe("stillExists: the harness's daemon", () => {
	it("probes the daemon the harness lives on", async () => {
		invokeMock.mockResolvedValue(true);
		const h = harness("claude", {
			sessionId: "s1",
			...harnessKeys("h-claude", asDaemonId("daemon-b")),
		});
		await stillExists(h);
		expect(invokeMock).toHaveBeenLastCalledWith("claude_session_exists", {
			daemon: "daemon-b",
			id: "s1",
		});
	});
});

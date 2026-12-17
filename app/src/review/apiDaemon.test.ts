import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, emitMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), emitMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ emit: emitMock }));

import { asDaemonId, roomKey } from "../daemonKeys.ts";
import { fetchScope, replyToThread, resolveThread } from "./api.ts";
import { fetchSignoff, setSignoff } from "./signoff.ts";

const B = asDaemonId("d-b");
const room = roomKey(B, "r1");

describe("review api names the room's daemon (#986)", () => {
	beforeEach(() => {
		invokeMock.mockReset().mockResolvedValue(undefined);
		emitMock.mockReset().mockResolvedValue(undefined);
	});

	it("sends daemon and the bare room id on a read", async () => {
		await fetchScope(room, "/w", "branch");
		expect(invokeMock).toHaveBeenCalledWith("review_scope", {
			daemon: "d-b",
			roomId: "r1",
			cwd: "/w",
			scope: "branch",
			commitSha: null,
		});
	});

	it("sends daemon on a comment write that carries no room id, and tags the emit", async () => {
		await resolveThread(room, "t1", true);
		expect(invokeMock).toHaveBeenCalledWith("review_resolve_thread", {
			daemon: "d-b",
			threadId: "t1",
			resolved: true,
		});
		expect(emitMock).toHaveBeenCalledWith("skein://review-changed", {
			daemon: "d-b",
			roomId: "r1",
		});
	});

	it("sends daemon on a reply and on the sign-off commands", async () => {
		await replyToThread(room, "t1", "hi");
		await fetchSignoff(room, "/w");
		await setSignoff(room, "/w", true);
		for (const call of invokeMock.mock.calls) {
			expect((call[1] as { daemon: string }).daemon).toBe("d-b");
		}
		expect(invokeMock).toHaveBeenCalledTimes(3);
	});
});

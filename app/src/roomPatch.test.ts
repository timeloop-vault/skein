import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import type { RoomCommand, RoomsExecuteOutcome } from "./roomCommands.ts";
import { defaultPatchDeps, patchHarness, patchRoom } from "./roomPatch.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const R = (id: string) => roomKey(TEST_DAEMON, id);
const H = (id: string) => harnessKey(TEST_DAEMON, id);

const ok: RoomsExecuteOutcome = { refused: [], revisions: [] };
const refused = (reason: string): RoomsExecuteOutcome => ({
	refused: [{ index: 0, reason }],
	revisions: [],
});

function setup(outcomes: RoomsExecuteOutcome[], fresh: (number | undefined)[] = []) {
	const sent: RoomCommand[][] = [];
	const daemons: string[] = [];
	const execute = vi.fn(async (daemon: string, commands: RoomCommand[]) => {
		daemons.push(daemon);
		sent.push(commands);
		return outcomes.shift() ?? ok;
	});
	const freshRevision = vi.fn(async () => fresh.shift());
	return {
		sent,
		daemons,
		execute,
		freshRevision,
		deps: { localRevision: () => 4, execute, freshRevision },
	};
}

const patch = (expectedRevision: number): RoomCommand[] => [
	{ type: "patchRoom", roomId: "r1", expectedRevision, fields: { task: "x" } },
];

describe("patchRoom", () => {
	it("succeeds on the first try with the local revision", async () => {
		const s = setup([ok]);
		await patchRoom(R("r1"), { task: "x" }, s.deps);
		expect(s.sent).toEqual([patch(4)]);
		expect(s.freshRevision).not.toHaveBeenCalled();
	});

	it("uses 0 when the local copy has no revision", async () => {
		const s = setup([ok]);
		await patchRoom(R("r1"), { task: "x" }, { ...s.deps, localRevision: () => undefined });
		expect(s.sent).toEqual([patch(0)]);
	});

	it("retries once with the fresh revision after stale_revision", async () => {
		const s = setup([refused("stale_revision"), ok], [9]);
		await patchRoom(R("r1"), { task: "x" }, s.deps);
		expect(s.sent).toEqual([patch(4), patch(9)]);
	});

	it("throws after three stale attempts", async () => {
		const s = setup(
			[refused("stale_revision"), refused("stale_revision"), refused("stale_revision")],
			[5, 6],
		);
		await expect(patchRoom(R("r1"), { task: "x" }, s.deps)).rejects.toThrow("stale_revision");
		expect(s.sent).toEqual([patch(4), patch(5), patch(6)]);
	});

	it("throws at once on any other refusal", async () => {
		const s = setup([refused("absent")]);
		await expect(patchRoom(R("r1"), { task: "x" }, s.deps)).rejects.toThrow("absent");
		expect(s.execute).toHaveBeenCalledTimes(1);
	});

	it("resolves quietly when the room is gone", async () => {
		const s = setup([refused("stale_revision")], [undefined]);
		await expect(patchRoom(R("r1"), { task: "x" }, s.deps)).resolves.toBeUndefined();
		expect(s.execute).toHaveBeenCalledTimes(1);
	});

	it("sends nothing for empty fields", async () => {
		const s = setup([ok]);
		await patchRoom(R("r1"), {}, s.deps);
		expect(s.execute).not.toHaveBeenCalled();
	});
});

const hpatch = (expectedRevision: number): RoomCommand[] => [
	{ type: "patchHarness", roomId: "r1", harnessId: "h1", expectedRevision, fields: { a: 1 } },
];

describe("patchHarness", () => {
	it("succeeds on the first try with the local revision", async () => {
		const s = setup([ok]);
		await patchHarness(R("r1"), H("h1"), { a: 1 }, s.deps);
		expect(s.sent).toEqual([hpatch(4)]);
		expect(s.freshRevision).not.toHaveBeenCalled();
	});

	it("retries with the fresh revision after stale_revision", async () => {
		const s = setup([refused("stale_revision"), ok], [9]);
		await patchHarness(R("r1"), H("h1"), { a: 1 }, s.deps);
		expect(s.sent).toEqual([hpatch(4), hpatch(9)]);
	});

	it("gives up after the maximum attempts", async () => {
		const s = setup(
			[refused("stale_revision"), refused("stale_revision"), refused("stale_revision")],
			[5, 6],
		);
		await expect(patchHarness(R("r1"), H("h1"), { a: 1 }, s.deps)).rejects.toThrow(
			"the daemon refused patchHarness: stale_revision (after 3 attempts)",
		);
		expect(s.sent).toEqual([hpatch(4), hpatch(5), hpatch(6)]);
	});

	it("resolves quietly when the room is gone", async () => {
		const s = setup([refused("stale_revision")], [undefined]);
		await expect(patchHarness(R("r1"), H("h1"), { a: 1 }, s.deps)).resolves.toBeUndefined();
		expect(s.execute).toHaveBeenCalledTimes(1);
	});

	it("throws at once on any other refusal", async () => {
		const s = setup([refused("owned_field")]);
		await expect(patchHarness(R("r1"), H("h1"), { a: 1 }, s.deps)).rejects.toThrow(
			"the daemon refused patchHarness: owned_field",
		);
		expect(s.execute).toHaveBeenCalledTimes(1);
	});

	it("sends nothing for empty fields", async () => {
		const s = setup([ok]);
		await patchHarness(R("r1"), H("h1"), {}, s.deps);
		expect(s.execute).not.toHaveBeenCalled();
	});
});

describe("two daemons (#986)", () => {
	it("sends to the daemon of the room's key, with the bare id", async () => {
		const b = asDaemonId("d-b");
		const s = setup([ok]);
		await patchRoom(roomKey(b, "r1"), { task: "x" }, s.deps);
		expect(s.daemons).toEqual(["d-b"]);
		expect(s.sent).toEqual([patch(4)]);
	});

	it("re-reads the revision of the same room's daemon after stale_revision", async () => {
		const b = asDaemonId("d-b");
		const seen: string[] = [];
		const s = setup([refused("stale_revision"), ok]);
		const freshRevision = vi.fn(async (room: string) => {
			seen.push(room);
			return 9;
		});
		await patchRoom(roomKey(b, "r1"), { task: "x" }, { ...s.deps, freshRevision });
		expect(seen).toEqual([roomKey(b, "r1")]);
		expect(s.daemons).toEqual(["d-b", "d-b"]);
		expect(s.sent).toEqual([patch(4), patch(9)]);
	});
});

describe("default freshRevision (#986)", () => {
	it("lists the room's own daemon and matches by bare id there", async () => {
		const b = asDaemonId("d-b");
		vi.mocked(invoke).mockResolvedValueOnce([
			{ id: "other", revision: 1 },
			{ id: "r1", revision: 12 },
		]);
		await expect(defaultPatchDeps.freshRevision(roomKey(b, "r1"))).resolves.toBe(12);
		expect(invoke).toHaveBeenLastCalledWith("rooms_list", { daemon: "d-b" });
	});
});

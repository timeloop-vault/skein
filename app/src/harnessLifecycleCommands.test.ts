import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import {
	addHarnessCommand,
	closeHarnessCommand,
	renameHarnessCommand,
	reorderHarnessesCommand,
	requestAddHarness,
	requestCloseHarness,
	requestRenameHarness,
	requestReorderHarnesses,
	requestSetActiveHarness,
	setActiveHarnessCommand,
	switchActiveHarness,
} from "./harnessLifecycleCommands.ts";
import { RequestedActiveHarness } from "./requestedActiveHarness.ts";
import type { CommandDeps, RoomCommand, RoomsExecuteOutcome } from "./roomCommands.ts";
import { roomKeys, TEST_DAEMON } from "./testDaemon.ts";
import type { Harness, Room } from "./types.ts";

const R = (id: string) => roomKey(TEST_DAEMON, id);
const H = (id: string) => harnessKey(TEST_DAEMON, id);

const room = (id: string, activeHarnessId: string) =>
	({ id, ...roomKeys(id), activeHarnessId }) as unknown as Room;

function deps(outcome: RoomsExecuteOutcome = { refused: [], revisions: [] }) {
	const sent: RoomCommand[][] = [];
	const daemons: string[] = [];
	const d: CommandDeps = {
		execute: vi.fn(async (daemon, commands) => {
			daemons.push(daemon);
			sent.push(commands);
			return outcome;
		}),
	};
	return { d, sent, daemons };
}

const h = { id: "h1", kind: "claude", name: "h1", cmd: ["claude"] } as unknown as Harness;

describe("harness lifecycle builders", () => {
	it("match the wire shapes", () => {
		expect(addHarnessCommand("r1", h, true)).toEqual({
			type: "addHarness",
			roomId: "r1",
			harness: h,
			activate: true,
		});
		expect(closeHarnessCommand("r1", "h1")).toEqual({
			type: "closeHarness",
			roomId: "r1",
			harnessId: "h1",
		});
		expect(renameHarnessCommand("r1", "h1", "n")).toEqual({
			type: "renameHarness",
			roomId: "r1",
			harnessId: "h1",
			name: "n",
		});
		expect(reorderHarnessesCommand("r1", ["b", "a"])).toEqual({
			type: "reorderHarnesses",
			roomId: "r1",
			harnessIds: ["b", "a"],
		});
	});
});

describe("harness lifecycle requests", () => {
	it("each sends one batch of one command", async () => {
		const { d, sent } = deps();
		await requestAddHarness(R("r1"), h, false, d);
		await requestCloseHarness(R("r1"), H("h1"), d);
		await requestRenameHarness(R("r1"), H("h1"), "n", d);
		await requestReorderHarnesses(R("r1"), ["b", "a"], d);
		expect(sent).toEqual([
			[addHarnessCommand("r1", h, false)],
			[closeHarnessCommand("r1", "h1")],
			[renameHarnessCommand("r1", "h1", "n")],
			[reorderHarnessesCommand("r1", ["b", "a"])],
		]);
	});

	it("sets the active harness with one setActiveHarness command", async () => {
		const { d, sent } = deps();
		expect(setActiveHarnessCommand("r1", "h2")).toEqual({
			type: "setActiveHarness",
			roomId: "r1",
			harnessId: "h2",
		});
		await requestSetActiveHarness(R("r1"), H("h2"), d);
		expect(sent).toEqual([[setActiveHarnessCommand("r1", "h2")]]);
	});

	it("switchActiveHarness skips the harness that is already active", async () => {
		const { d, sent } = deps();
		await switchActiveHarness([room("r1", "h1")], R("r1"), H("h1"), d);
		expect(sent).toEqual([]);
		await switchActiveHarness([room("r1", "h1")], R("r1"), H("h2"), d);
		expect(sent).toEqual([[setActiveHarnessCommand("r1", "h2")]]);
	});

	it("switchActiveHarness on an unknown_harness refusal does not throw", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
		const { d, sent } = deps({ refused: [{ index: 0, reason: "unknown_harness" }], revisions: [] });
		const rooms = [room("r1", "h1")];
		await expect(switchActiveHarness(rooms, R("r1"), H("gone"), d)).resolves.toBeUndefined();
		expect(sent).toHaveLength(1);
		// No local write: the input state is untouched.
		expect(rooms[0]?.activeHarnessId).toBe("h1");
		expect(warn).toHaveBeenCalledTimes(1);
		warn.mockRestore();
	});

	it("switchActiveHarness A -> B -> A before the event sends both", async () => {
		const { d, sent } = deps();
		const memory = new RequestedActiveHarness();
		const rooms = [room("r1", "a")];
		const opts = { memory, now: () => 10 };
		await switchActiveHarness(rooms, R("r1"), H("b"), d, opts);
		await switchActiveHarness(rooms, R("r1"), H("a"), d, opts);
		expect(sent).toEqual([
			[setActiveHarnessCommand("r1", "b")],
			[setActiveHarnessCommand("r1", "a")],
		]);
	});

	it("switchActiveHarness skips a repeat of the pending request and clears it on refusal", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
		const { d, sent } = deps({ refused: [{ index: 0, reason: "unknown_harness" }], revisions: [] });
		const memory = new RequestedActiveHarness();
		const onRefused = vi.fn();
		const rooms = [room("r1", "a")];
		const p = switchActiveHarness(rooms, R("r1"), H("b"), d, { memory, now: () => 0, onRefused });
		await switchActiveHarness(rooms, R("r1"), H("b"), d, { memory, now: () => 1 });
		await p;
		expect(sent).toHaveLength(1);
		await p;
		expect(onRefused).toHaveBeenCalledWith(R("r1"));
		expect(memory.pending(room("r1", "a") as never, 2)).toBeNull();
		warn.mockRestore();
	});

	it("a switch on daemon B goes to B and is remembered per daemon (#986)", async () => {
		const b = asDaemonId("d-b");
		const { d, sent, daemons } = deps();
		const memory = new RequestedActiveHarness();
		const onB = { ...room("r1", "a"), ...roomKeys("r1", b) } as Room;
		const rooms = [room("r1", "a"), onB];
		await switchActiveHarness(rooms, roomKey(b, "r1"), harnessKey(b, "b"), d, {
			memory,
			now: () => 0,
		});
		expect(daemons).toEqual(["d-b"]);
		expect(sent).toEqual([[setActiveHarnessCommand("r1", "b")]]);
		// The same ids on the local daemon are untouched by that request.
		await switchActiveHarness(rooms, R("r1"), H("b"), d, { memory, now: () => 1 });
		expect(daemons).toEqual(["d-b", TEST_DAEMON]);
	});

	it("throws when the daemon refuses", async () => {
		const { d } = deps({ refused: [{ index: 0, reason: "absent" }], revisions: [] });
		await expect(requestCloseHarness(R("r1"), H("h1"), d)).rejects.toThrow(
			"the daemon refused closeHarness: absent",
		);
	});
});

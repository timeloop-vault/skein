import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./roomsFlush.ts", () => ({ drainRoomsBounded: vi.fn() }));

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
import type { Harness, Room } from "./types.ts";

const room = (id: string, activeHarnessId: string) => ({ id, activeHarnessId }) as unknown as Room;

function deps(outcome: RoomsExecuteOutcome = { refused: [], revisions: [] }) {
	const sent: RoomCommand[][] = [];
	const d: CommandDeps = {
		drain: vi.fn(async () => undefined),
		execute: vi.fn(async (commands) => {
			sent.push(commands);
			return outcome;
		}),
	};
	return { d, sent };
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
		await requestAddHarness("r1", h, false, d);
		await requestCloseHarness("r1", "h1", d);
		await requestRenameHarness("r1", "h1", "n", d);
		await requestReorderHarnesses("r1", ["b", "a"], d);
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
		await requestSetActiveHarness("r1", "h2", d);
		expect(sent).toEqual([[setActiveHarnessCommand("r1", "h2")]]);
	});

	it("switchActiveHarness skips the harness that is already active", async () => {
		const { d, sent } = deps();
		await switchActiveHarness([room("r1", "h1")], "r1", "h1", d);
		expect(sent).toEqual([]);
		await switchActiveHarness([room("r1", "h1")], "r1", "h2", d);
		expect(sent).toEqual([[setActiveHarnessCommand("r1", "h2")]]);
	});

	it("switchActiveHarness on an unknown_harness refusal does not throw", async () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
		const { d, sent } = deps({ refused: [{ index: 0, reason: "unknown_harness" }], revisions: [] });
		const rooms = [room("r1", "h1")];
		await expect(switchActiveHarness(rooms, "r1", "gone", d)).resolves.toBeUndefined();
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
		await switchActiveHarness(rooms, "r1", "b", d, opts);
		await switchActiveHarness(rooms, "r1", "a", d, opts);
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
		const p = switchActiveHarness(rooms, "r1", "b", d, { memory, now: () => 0, onRefused });
		await switchActiveHarness(rooms, "r1", "b", d, { memory, now: () => 1 });
		await p;
		expect(sent).toHaveLength(1);
		await p;
		expect(onRefused).toHaveBeenCalledWith("r1");
		expect(memory.pending(room("r1", "a") as never, 2)).toBeNull();
		warn.mockRestore();
	});

	it("throws when the daemon refuses", async () => {
		const { d } = deps({ refused: [{ index: 0, reason: "absent" }], revisions: [] });
		await expect(requestCloseHarness("r1", "h1", d)).rejects.toThrow(
			"the daemon refused closeHarness: absent",
		);
	});
});

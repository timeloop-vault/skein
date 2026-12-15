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
} from "./harnessLifecycleCommands.ts";
import type { CommandDeps, RoomCommand, RoomsExecuteOutcome } from "./roomCommands.ts";
import type { Harness } from "./types.ts";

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

	it("throws when the daemon refuses", async () => {
		const { d } = deps({ refused: [{ index: 0, reason: "absent" }], revisions: [] });
		await expect(requestCloseHarness("r1", "h1", d)).rejects.toThrow(
			"the daemon refused closeHarness: absent",
		);
	});
});

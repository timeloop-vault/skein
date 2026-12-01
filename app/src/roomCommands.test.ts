import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./roomsFlush.ts", () => ({ drainRoomsBounded: vi.fn() }));

import {
	type CommandDeps,
	executeRoomCommands,
	type RoomCommand,
	requestRestart,
	restartCommandsFor,
} from "./roomCommands.ts";
import type { Harness, Room } from "./types.ts";

function deps(refused: { index: number; reason: string }[] = []) {
	const order: string[] = [];
	const sent: RoomCommand[][] = [];
	const d: CommandDeps = {
		drain: vi.fn(async () => void order.push("drain")),
		execute: vi.fn(async (commands) => {
			order.push("execute");
			sent.push(commands);
			return { refused, revisions: [] };
		}),
	};
	return { d, order, sent };
}

const harness = (id: string, kind: Harness["kind"]): Harness =>
	({ id, kind, name: id, cmd: [kind] }) as unknown as Harness;

describe("requestRestart", () => {
	it("drains the room sync, then sends exactly one restartHarness command", async () => {
		const { d, order, sent } = deps();
		await requestRestart("r1", "h1", d);
		expect(order).toEqual(["drain", "execute"]);
		expect(sent).toEqual([[{ type: "restartHarness", roomId: "r1", harnessId: "h1" }]]);
	});

	it("rejects when the daemon refuses the command", async () => {
		const { d } = deps([{ index: 0, reason: "absent" }]);
		await expect(requestRestart("r1", "h1", d)).rejects.toThrow("restartHarness: absent");
	});
});

describe("restartCommandsFor / executeRoomCommands", () => {
	const room = {
		id: "r1",
		harnesses: [harness("h1", "claude"), harness("h2", "files"), harness("h3", "opencode")],
	} as unknown as Room;

	it("one restart per PTY harness of the room, none for a non-PTY one", () => {
		expect(restartCommandsFor(room)).toEqual([
			{ type: "restartHarness", roomId: "r1", harnessId: "h1" },
			{ type: "restartHarness", roomId: "r1", harnessId: "h3" },
		]);
	});

	it("sends the repoint's restarts in one batch after the drain", async () => {
		const { d, order, sent } = deps();
		await executeRoomCommands(restartCommandsFor(room), d);
		expect(order).toEqual(["drain", "execute"]);
		expect(sent).toHaveLength(1);
		expect(sent[0]).toHaveLength(2);
	});

	it("sends nothing for an empty batch", async () => {
		const { d } = deps();
		await executeRoomCommands([], d);
		expect(d.drain).not.toHaveBeenCalled();
		expect(d.execute).not.toHaveBeenCalled();
	});
});

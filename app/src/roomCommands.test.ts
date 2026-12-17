import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { asDaemonId, harnessKey, roomKey } from "./daemonKeys.ts";
import {
	type CommandDeps,
	executeForRooms,
	executeRoomCommands,
	type RoomCommand,
	releaseShellClaimCommand,
	requestRestart,
	requestStartShell,
	restartCommand,
	restartCommandsFor,
	setShellClaimCommand,
	startShellCommand,
} from "./roomCommands.ts";
import { TEST_DAEMON } from "./testDaemon.ts";
import type { Harness, Room } from "./types.ts";

const R = (id: string) => roomKey(TEST_DAEMON, id);
const H = (id: string) => harnessKey(TEST_DAEMON, id);

function deps(refused: { index: number; reason: string }[] = []) {
	const order: string[] = [];
	const sent: RoomCommand[][] = [];
	const daemons: string[] = [];
	const d: CommandDeps = {
		execute: vi.fn(async (daemon, commands) => {
			order.push("execute");
			daemons.push(daemon);
			sent.push(commands);
			return { refused, revisions: [] };
		}),
	};
	return { d, order, sent, daemons };
}

const harness = (id: string, kind: Harness["kind"]): Harness =>
	({ id, kind, name: id, cmd: [kind] }) as unknown as Harness;

describe("requestRestart", () => {
	it("sends exactly one restartHarness command", async () => {
		const { d, order, sent } = deps();
		await requestRestart(R("r1"), H("h1"), d);
		expect(order).toEqual(["execute"]);
		expect(sent).toEqual([[{ type: "restartHarness", roomId: "r1", harnessId: "h1" }]]);
	});

	it("names the daemon of the room and sends the bare ids (#986)", async () => {
		const b = asDaemonId("d-b");
		const { d, sent, daemons } = deps();
		await requestRestart(roomKey(b, "r1"), harnessKey(b, "h1"), d);
		expect(daemons).toEqual(["d-b"]);
		expect(sent).toEqual([[{ type: "restartHarness", roomId: "r1", harnessId: "h1" }]]);
	});

	it("rejects when the daemon refuses the command", async () => {
		const { d } = deps([{ index: 0, reason: "absent" }]);
		await expect(requestRestart(R("r1"), H("h1"), d)).rejects.toThrow("restartHarness: absent");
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

	it("sends the repoint's restarts in one batch", async () => {
		const { d, order, sent } = deps();
		await executeRoomCommands(TEST_DAEMON, restartCommandsFor(room), d);
		expect(order).toEqual(["execute"]);
		expect(sent).toHaveLength(1);
		expect(sent[0]).toHaveLength(2);
	});

	it("sends nothing for an empty batch", async () => {
		const { d } = deps();
		await executeRoomCommands(TEST_DAEMON, [], d);
		expect(d.execute).not.toHaveBeenCalled();
	});
});

describe("shell intent builders (#758)", () => {
	it("startShell carries the argv", () => {
		expect(startShellCommand("r", "h", ["sh", "-l"])).toEqual({
			type: "startShell",
			roomId: "r",
			harnessId: "h",
			argv: ["sh", "-l"],
		});
	});

	it("setShellClaim omits port when undefined and carries it otherwise", () => {
		const bare = setShellClaimCommand("r", "h", "s");
		expect(JSON.stringify(bare)).toBe(
			'{"type":"setShellClaim","roomId":"r","harnessId":"h","sessionId":"s"}',
		);
		expect(setShellClaimCommand("r", "h", "s", 7)).toMatchObject({ port: 7 });
	});

	it("releaseShellClaim has only the ids", () => {
		expect(releaseShellClaimCommand("r", "h")).toEqual({
			type: "releaseShellClaim",
			roomId: "r",
			harnessId: "h",
		});
	});

	it("requestStartShell sends exactly one command", async () => {
		const { d, sent } = deps();
		await requestStartShell(R("r"), H("h"), ["sh"], d);
		expect(sent).toEqual([[{ type: "startShell", roomId: "r", harnessId: "h", argv: ["sh"] }]]);
	});
});

describe("executeRoomCommands ordering", () => {
	const outcome = { refused: [], revisions: [] };
	const cmd = (id: string) => restartCommand("r", id);

	it("executes in call order even when the first execute is slower", async () => {
		const order: string[] = [];
		let releaseFirst: () => void = () => {};
		const slow: CommandDeps = {
			execute: async (_daemon, c) => {
				const id = c[0]?.type === "restartHarness" ? c[0].harnessId : "?";
				if (id === "first") await new Promise<void>((r) => (releaseFirst = r));
				order.push(id);
				return outcome;
			},
		};
		const fast: CommandDeps = slow;
		const a = executeRoomCommands(TEST_DAEMON, [cmd("first")], slow);
		const b = executeRoomCommands(TEST_DAEMON, [cmd("second")], fast);
		await Promise.resolve();
		releaseFirst();
		await Promise.all([a, b]);
		expect(order).toEqual(["first", "second"]);
	});

	it("a rejected call does not block or fail the next one", async () => {
		const failing: CommandDeps = {
			execute: vi.fn(async () => Promise.reject(new Error("boom"))),
		};
		const execute = vi.fn(async () => outcome);
		const ok: CommandDeps = { execute };
		const a = executeRoomCommands(TEST_DAEMON, [cmd("a")], failing);
		const b = executeRoomCommands(TEST_DAEMON, [cmd("b")], ok);
		await expect(a).rejects.toThrow("boom");
		await expect(b).resolves.toBeUndefined();
		expect(execute).toHaveBeenCalledTimes(1);
	});
});

describe("executeForRooms (#986)", () => {
	it("sends one call per daemon, each with that daemon's bare ids", async () => {
		const b = asDaemonId("d-b");
		const { d, sent, daemons } = deps();
		await executeForRooms(
			[R("r1"), roomKey(b, "r1"), R("r2")],
			(ids) => ids.map((id) => ({ type: "deleteRoom", roomId: id })),
			d,
		);
		expect(daemons).toEqual([TEST_DAEMON, "d-b"]);
		expect(sent).toEqual([
			[
				{ type: "deleteRoom", roomId: "r1" },
				{ type: "deleteRoom", roomId: "r2" },
			],
			[{ type: "deleteRoom", roomId: "r1" }],
		]);
	});
});

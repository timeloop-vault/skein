import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./roomsFlush.ts", () => ({ drainRoomsBounded: vi.fn() }));

import {
	type CommandDeps,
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
		await requestStartShell("r", "h", ["sh"], d);
		expect(sent).toEqual([[{ type: "startShell", roomId: "r", harnessId: "h", argv: ["sh"] }]]);
	});
});

describe("executeRoomCommands ordering", () => {
	const outcome = { refused: [], revisions: [] };
	const cmd = (id: string) => restartCommand("r", id);

	it("executes in call order even when the first drain is slower", async () => {
		const order: string[] = [];
		let releaseFirst: () => void = () => {};
		const slow: CommandDeps = {
			drain: () => new Promise<void>((r) => (releaseFirst = r)),
			execute: async (c) => {
				order.push(c[0]?.type === "restartHarness" ? c[0].harnessId : "?");
				return outcome;
			},
		};
		const fast: CommandDeps = { ...slow, drain: () => Promise.resolve() };
		const a = executeRoomCommands([cmd("first")], slow);
		const b = executeRoomCommands([cmd("second")], fast);
		await Promise.resolve();
		releaseFirst();
		await Promise.all([a, b]);
		expect(order).toEqual(["first", "second"]);
	});

	it("a rejected call does not block or fail the next one", async () => {
		const failing: CommandDeps = {
			drain: () => Promise.reject(new Error("boom")),
			execute: vi.fn(),
		};
		const execute = vi.fn(async () => outcome);
		const ok: CommandDeps = { drain: () => Promise.resolve(), execute };
		const a = executeRoomCommands([cmd("a")], failing);
		const b = executeRoomCommands([cmd("b")], ok);
		await expect(a).rejects.toThrow("boom");
		await expect(b).resolves.toBeUndefined();
		expect(execute).toHaveBeenCalledTimes(1);
	});
});

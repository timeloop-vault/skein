import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./roomsFlush.ts", () => ({ drainRoomsBounded: vi.fn() }));

import type { CommandDeps, RoomCommand } from "./roomCommands.ts";
import {
	repointCommands,
	requestArchiveAndRetireRoom,
	requestArchiveRoom,
	requestCreateRoom,
	requestCreateRooms,
	requestDeleteRooms,
	requestRenameRoom,
	requestReorderRooms,
	requestSetRoomsRetired,
	requestUnarchiveRoom,
} from "./roomLifecycleCommands.ts";
import type { Harness, Room } from "./types.ts";

function deps() {
	const sent: RoomCommand[][] = [];
	const d: CommandDeps = {
		drain: vi.fn(async () => undefined),
		execute: vi.fn(async (commands) => {
			sent.push(commands);
			return { refused: [], revisions: [] };
		}),
	};
	return { d, sent };
}

const harness = (id: string, kind: Harness["kind"]): Harness =>
	({ id, kind, name: id, cmd: [kind] }) as unknown as Harness;

const room = (id: string, harnesses: Harness[] = []): Room => ({
	id,
	name: id,
	task: "",
	status: "idle",
	badge: 0,
	harnesses,
	activeHarnessId: "",
});

describe("lifecycle requests", () => {
	it("sends the exact wire shape of each single command", async () => {
		const { d, sent } = deps();
		const r = room("r1");
		await requestCreateRoom(r, d);
		await requestRenameRoom("r1", "New", d);
		await requestArchiveRoom("r1", d);
		await requestUnarchiveRoom("r1", d);
		await requestReorderRooms(["b", "a"], d);
		expect(sent).toEqual([
			[{ type: "createRoom", room: r }],
			[{ type: "renameRoom", roomId: "r1", name: "New" }],
			[{ type: "archiveRoom", roomId: "r1" }],
			[{ type: "unarchiveRoom", roomId: "r1" }],
			[{ type: "reorderRooms", roomIds: ["b", "a"] }],
		]);
	});

	it("archives then retires in one batch", async () => {
		const { d, sent } = deps();
		await requestArchiveAndRetireRoom("r1", d);
		expect(sent).toEqual([
			[
				{ type: "archiveRoom", roomId: "r1" },
				{ type: "setRoomRetired", roomId: "r1", retired: true },
			],
		]);
	});

	it("batches create, delete and retire in input order", async () => {
		const { d, sent } = deps();
		await requestCreateRooms([room("a"), room("b")], d);
		await requestDeleteRooms(["a", "b"], d);
		await requestSetRoomsRetired(["a", "b"], false, d);
		expect(sent.map((b) => b.map((c) => c.type))).toEqual([
			["createRoom", "createRoom"],
			["deleteRoom", "deleteRoom"],
			["setRoomRetired", "setRoomRetired"],
		]);
		expect(sent[2]).toEqual([
			{ type: "setRoomRetired", roomId: "a", retired: false },
			{ type: "setRoomRetired", roomId: "b", retired: false },
		]);
	});
});

describe("repointCommands", () => {
	const r = room("r1", [harness("h1", "claude"), harness("h2", "files"), harness("h3", "copilot")]);

	it("leaves absent optional keys out of the JSON", () => {
		const [cmd] = repointCommands(r, { cwd: "/x" }, false);
		expect(JSON.stringify(cmd)).toBe('{"type":"repointRoom","roomId":"r1","cwd":"/x"}');
	});

	it("carries repoRoot and repoIdentity when given", () => {
		const repoIdentity = { rootCommits: ["abc"] };
		expect(repointCommands(r, { cwd: "/x", repoRoot: "/y", repoIdentity }, false)).toEqual([
			{ type: "repointRoom", roomId: "r1", cwd: "/x", repoRoot: "/y", repoIdentity },
		]);
	});

	it("follows the repoint with a restart of each PTY harness", () => {
		expect(repointCommands(r, { cwd: "/x" }, true)).toEqual([
			{ type: "repointRoom", roomId: "r1", cwd: "/x" },
			{ type: "restartHarness", roomId: "r1", harnessId: "h1" },
			{ type: "restartHarness", roomId: "r1", harnessId: "h3" },
		]);
	});
});

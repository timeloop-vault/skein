import { describe, expect, it, vi } from "vitest";
import { asDaemonId, harnessKey, roomKey } from "../daemonKeys.ts";
import type { CommandDeps } from "../roomCommands.ts";
import {
	acceptFolderTrust,
	answerStructuredPermission,
	answerStructuredQuestion,
	cancelStructuredTurn,
	type ItemChannel,
	listStructuredPermissions,
	listStructuredQuestions,
	onStructuredPermissionsChanged,
	onStructuredQuestionsChanged,
	readFolderTrust,
	type StructuredDeps,
	setHarnessFrontEnd,
	setHarnessFrontEndCommand,
	setStructuredConfigOption,
	subscribeStructured,
} from "./api.ts";
import type { FolderTrustReport, StructuredStreamItem } from "./types.ts";

const DA = asDaemonId("da");
const DB = asDaemonId("db");
const H1 = harnessKey(DA, "h1");

type Call = { command: string; args: Record<string, unknown> };

function fakeDeps(replies: Record<string, unknown> = {}) {
	const calls: Call[] = [];
	const channel: ItemChannel = { onmessage: () => {} };
	let releaseAttach: (() => void) | undefined;
	let holdAttach = false;
	const deps: StructuredDeps = {
		invoke: async <T>(command: string, args: Record<string, unknown>) => {
			calls.push({ command, args });
			if (command === "structured_attach" && holdAttach) {
				await new Promise<void>((r) => {
					releaseAttach = r;
				});
			}
			return (replies[command] ?? null) as T;
		},
		newChannel: () => channel,
		pageGen: () => ({ pageGen: 4 }),
		listen: vi.fn(async () => () => {}),
	};
	return {
		deps,
		calls,
		channel,
		hold: () => {
			holdAttach = true;
		},
		release: () => releaseAttach?.(),
	};
}

const live: StructuredStreamItem = { kind: "live" };
const attached: StructuredStreamItem = {
	kind: "attached",
	sessionId: null,
	running: false,
	truncated: false,
};

describe("subscribeStructured", () => {
	it("attaches with the harness id, a channel and the page generation", async () => {
		const f = fakeDeps({ structured_attach: { attachId: 9 } });
		await subscribeStructured(H1, () => {}, f.deps);
		expect(f.calls).toEqual([
			{
				command: "structured_attach",
				args: { harnessId: "h1", daemon: "da", onItem: f.channel, pageGen: 4 },
			},
		]);
	});

	it("delivers items in order", async () => {
		const f = fakeDeps({ structured_attach: { attachId: 9 } });
		const got: StructuredStreamItem[] = [];
		await subscribeStructured(H1, (i) => got.push(i), f.deps);
		f.channel.onmessage(attached);
		f.channel.onmessage({ kind: "ended", seq: 1, reason: "x" });
		f.channel.onmessage(live);
		expect(got.map((i) => i.kind)).toEqual(["attached", "ended", "live"]);
	});

	it("delivers items that arrive before the attach reply", async () => {
		const f = fakeDeps({ structured_attach: { attachId: 9 } });
		f.hold();
		const got: StructuredStreamItem[] = [];
		const pending = subscribeStructured(H1, (i) => got.push(i), f.deps);
		f.channel.onmessage(attached);
		f.release();
		await pending;
		expect(got).toEqual([attached]);
	});

	it("unsubscribe silences later items and detaches once with the attach id", async () => {
		const f = fakeDeps({ structured_attach: { attachId: 9 } });
		const got: StructuredStreamItem[] = [];
		const unsubscribe = await subscribeStructured(H1, (i) => got.push(i), f.deps);
		f.channel.onmessage(attached);
		const first = unsubscribe();
		f.channel.onmessage(live);
		await first;
		await unsubscribe();
		expect(got).toEqual([attached]);
		const detaches = f.calls.filter((c) => c.command === "structured_detach");
		expect(detaches).toEqual([
			{ command: "structured_detach", args: { harnessId: "h1", daemon: "da", attachId: 9 } },
		]);
	});
});

describe("permissions and cancel", () => {
	it("lists dialogs", async () => {
		const f = fakeDeps({ structured_permissions: [] });
		expect(await listStructuredPermissions(H1, f.deps)).toEqual([]);
		expect(f.calls).toEqual([
			{ command: "structured_permissions", args: { harnessId: "h1", daemon: "da" } },
		]);
	});

	it("answers with the request id as given", async () => {
		const f = fakeDeps();
		await answerStructuredPermission(H1, 7, { outcome: "selected", optionId: "allow" }, f.deps);
		await answerStructuredPermission(H1, "7", { outcome: "cancelled" }, f.deps);
		expect(f.calls).toEqual([
			{
				command: "structured_permission_answer",
				args: {
					harnessId: "h1",
					daemon: "da",
					requestId: 7,
					outcome: { outcome: "selected", optionId: "allow" },
				},
			},
			{
				command: "structured_permission_answer",
				args: { harnessId: "h1", daemon: "da", requestId: "7", outcome: { outcome: "cancelled" } },
			},
		]);
	});

	it("cancels the turn", async () => {
		const f = fakeDeps();
		await cancelStructuredTurn(H1, f.deps);
		expect(f.calls).toEqual([
			{ command: "structured_cancel_turn", args: { harnessId: "h1", daemon: "da" } },
		]);
	});

	it("sets a config option", async () => {
		const f = fakeDeps();
		await setStructuredConfigOption(H1, "model", "opus", f.deps);
		expect(f.calls).toEqual([
			{
				command: "structured_set_config_option",
				args: { harnessId: "h1", daemon: "da", configId: "model", value: "opus" },
			},
		]);
	});

	it("listens on the structured-permissions event", async () => {
		const f = fakeDeps();
		const cb = vi.fn();
		await onStructuredPermissionsChanged(cb, f.deps);
		expect(f.deps.listen).toHaveBeenCalledWith("skein://structured-permissions", cb);
	});
});

describe("questions", () => {
	it("lists questions", async () => {
		const f = fakeDeps({ structured_questions: [] });
		expect(await listStructuredQuestions(H1, f.deps)).toEqual([]);
		expect(f.calls).toEqual([
			{ command: "structured_questions", args: { harnessId: "h1", daemon: "da" } },
		]);
	});

	it("answers by the question id", async () => {
		const f = fakeDeps();
		const answered = {
			outcome: "answered" as const,
			answers: [{ selected: ["a"], text: "n" }],
		};
		await answerStructuredQuestion(H1, "q_1", answered, f.deps);
		await answerStructuredQuestion(H1, "q_2", { outcome: "declined" }, f.deps);
		expect(f.calls).toEqual([
			{
				command: "structured_question_answer",
				args: { harnessId: "h1", daemon: "da", questionId: "q_1", outcome: answered },
			},
			{
				command: "structured_question_answer",
				args: {
					harnessId: "h1",
					daemon: "da",
					questionId: "q_2",
					outcome: { outcome: "declined" },
				},
			},
		]);
	});

	it("listens on the structured-questions event", async () => {
		const f = fakeDeps();
		const cb = vi.fn();
		await onStructuredQuestionsChanged(cb, f.deps);
		expect(f.deps.listen).toHaveBeenCalledWith("skein://structured-questions", cb);
	});
});

describe("folder trust", () => {
	it("reads the report from the harness's daemon and passes it through", async () => {
		const report: FolderTrustReport = {
			state: "untrusted",
			folder: "/repo",
			coversWorktrees: true,
			brings: [],
			uninspected: [],
			token: "t1",
		};
		const f = fakeDeps({ structured_folder_trust: report });
		expect(await readFolderTrust(H1, f.deps)).toEqual(report);
		expect(f.calls).toEqual([
			{ command: "structured_folder_trust", args: { harnessId: "h1", daemon: "da" } },
		]);
	});

	it("accepts with the report's token", async () => {
		const f = fakeDeps();
		await acceptFolderTrust(harnessKey(DB, "h1"), "t1", f.deps);
		expect(f.calls).toEqual([
			{
				command: "structured_folder_trust_accept",
				args: { harnessId: "h1", daemon: "db", token: "t1" },
			},
		]);
	});
});

describe("front end command", () => {
	it("builds the exact command", () => {
		expect(setHarnessFrontEndCommand("r", "h", "structured")).toEqual({
			type: "setHarnessFrontEnd",
			roomId: "r",
			harnessId: "h",
			frontEnd: "structured",
		});
	});

	it("sends it through executeRoomCommands, to the room's daemon with bare ids", async () => {
		const execute = vi.fn(async () => ({ refused: [], revisions: [] }));
		const deps: CommandDeps = { execute };
		await setHarnessFrontEnd(roomKey(DB, "r"), harnessKey(DB, "h"), "pty", deps);
		expect(execute).toHaveBeenCalledWith(DB, [
			{ type: "setHarnessFrontEnd", roomId: "r", harnessId: "h", frontEnd: "pty" },
		]);
	});
});

describe("two daemons holding the same harness id", () => {
	it("each call names its own daemon", async () => {
		const f = fakeDeps();
		await cancelStructuredTurn(harnessKey(DA, "h1"), f.deps);
		await cancelStructuredTurn(harnessKey(DB, "h1"), f.deps);
		expect(f.calls.map((c) => c.args.daemon)).toEqual(["da", "db"]);
		expect(f.calls.map((c) => c.args.harnessId)).toEqual(["h1", "h1"]);
	});
});

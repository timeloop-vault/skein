// #986 acceptance, part 2 (routed): every call about a harness or room of
// daemon B names B and carries bare ids; the same call for A names A. Both
// daemons hold room "r1" with harness "h1". `invoke` is mocked as the
// per-module tests do, and the real senders run on top of it.

import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
	calls: [] as Array<{ cmd: string; args: Record<string, unknown> }>,
}));

vi.mock("@tauri-apps/api/core", () => ({
	Channel: class {
		onmessage: (e: unknown) => void = () => {};
	},
	invoke: (cmd: string, args: Record<string, unknown>) => {
		h.calls.push({ cmd, args });
		if (cmd === "rooms_execute") return Promise.resolve({ refused: [], revisions: [] });
		if (cmd === "harness_gate_check" || cmd === "harness_send_prompt") {
			return Promise.resolve({ ok: true });
		}
		return Promise.resolve(undefined);
	},
}));
vi.mock("@tauri-apps/api/event", () => ({ emit: vi.fn(), listen: vi.fn() }));
vi.mock("./frontendLog.ts", () => ({ logBoth: vi.fn(), logToRust: vi.fn() }));
vi.mock("./perfTelemetry.ts", () => ({ span: <T>(_name: string, fn: () => T): T => fn() }));

import type { Channel } from "@tauri-apps/api/core";
import { asDaemonId, daemonOfHarness, harnessKey, roomKey } from "./daemonKeys.ts";
import { checkGate } from "./gateCheck.ts";
import { ensureRunning, type PtyEvent } from "./harnessEnsure.ts";
import { sendPrompt } from "./harnessInputSend.ts";
import { requestSetActiveHarness } from "./harnessLifecycleCommands.ts";
import { type RoomActionsIo, startRoomActionsRun } from "./liveContext/roomActionsRun.ts";
import { emptyRows, type RowsState } from "./liveContext/roomRows.ts";
import { sendPhaseInput } from "./phaseInput.ts";
import { fetchScope } from "./review/api.ts";
import { requestRestart } from "./roomCommands.ts";
import { requestRenameRoom } from "./roomLifecycleCommands.ts";

const A = asDaemonId("d-a");
const B = asDaemonId("d-b");

const called = (cmd: string) => h.calls.filter((c) => c.cmd === cmd).map((c) => c.args);

beforeEach(() => {
	h.calls.length = 0;
});

describe("two daemons holding the same room and harness ids: routed", () => {
	it("a rename for B's room sends rooms_execute to B with the bare id; A's goes to A", async () => {
		await requestRenameRoom(roomKey(B, "r1"), "b-name");
		await requestRenameRoom(roomKey(A, "r1"), "a-name");
		const sent = called("rooms_execute");
		expect(sent).toHaveLength(2);
		expect(sent[0]).toMatchObject({
			daemon: B,
			commands: [{ type: "renameRoom", roomId: "r1", name: "b-name" }],
		});
		expect(sent[1]).toMatchObject({
			daemon: A,
			commands: [{ type: "renameRoom", roomId: "r1", name: "a-name" }],
		});
	});

	it("a restart and an active-harness switch for B's harness name B", async () => {
		await requestRestart(roomKey(B, "r1"), harnessKey(B, "h1"));
		await requestSetActiveHarness(roomKey(B, "r1"), harnessKey(B, "h1"));
		expect(called("rooms_execute")).toMatchObject([
			{ daemon: B, commands: [{ type: "restartHarness", roomId: "r1", harnessId: "h1" }] },
			{ daemon: B, commands: [{ type: "setActiveHarness", roomId: "r1", harnessId: "h1" }] },
		]);
	});

	it("a phase input for B's harness sends B and the bare harness id", () => {
		sendPhaseInput(harnessKey(B, "h1"), { kind: "startFailed" });
		sendPhaseInput(harnessKey(A, "h1"), { kind: "startFailed" });
		expect(called("harness_phase_input")).toEqual([
			{ daemon: B, harnessId: "h1", input: { kind: "startFailed" } },
			{ daemon: A, harnessId: "h1", input: { kind: "startFailed" } },
		]);
	});

	it("a prompt send and a gate check for B's harness name B", async () => {
		await sendPrompt(harnessKey(B, "h1"), "hello");
		await checkGate(harnessKey(B, "h1"), "hello", "send");
		await checkGate(harnessKey(A, "h1"), null, "insert");
		expect(called("harness_send_prompt")).toEqual([{ daemon: B, harnessId: "h1", body: "hello" }]);
		expect(called("harness_gate_check")).toEqual([
			{ daemon: B, harnessId: "h1", body: "hello", mode: "send" },
			{ daemon: A, harnessId: "h1", body: null, mode: "insert" },
		]);
	});

	it("the terminal's ensure args for B's harness carry B", async () => {
		const key = harnessKey(B, "h1");
		await ensureRunning({
			daemon: daemonOfHarness(key),
			roomId: "r1",
			harnessId: "h1",
			rows: 24,
			cols: 80,
			envProfile: undefined,
			expectCmd: ["shell"],
			expectLaunch: undefined,
			onEvent: {} as Channel<PtyEvent>,
		} as unknown as Parameters<typeof ensureRunning>[0]);
		expect(called("harness_ensure_running")).toMatchObject([
			{ daemon: B, roomId: "r1", harnessId: "h1" },
		]);
	});

	it("a review fetch for B's room sends B and the bare room id", async () => {
		await fetchScope(roomKey(B, "r1"), "/w", "branch");
		expect(called("review_scope")).toMatchObject([{ daemon: B, roomId: "r1" }]);
	});

	it("a live-context backfill for B's room asks B, and A's live rows stay out of it", async () => {
		const asked: Array<[string, string]> = [];
		const views: RowsState[] = [];
		let handler: ((e: { payload: Record<string, unknown> }) => void) | undefined;
		let resolve: (rows: never[]) => void = () => {};
		const io = {
			listen: (cb: typeof handler) => {
				handler = cb;
				return Promise.resolve(() => {});
			},
			fetchBackfill: (daemon: string, roomId: string) => {
				asked.push([daemon, roomId]);
				return new Promise<never[]>((r) => {
					resolve = r;
				});
			},
			setView: (s: RowsState) => views.push(s),
			setLoading: () => {},
		} as unknown as RoomActionsIo;
		const refs = {
			stateRef: { current: emptyRows() },
			pendingRef: { current: [] },
			visibleRef: { current: true },
			deriveRef: { current: false },
			flushRef: { current: () => {} },
			idsRef: { current: new Set<number>() },
			liveIdsRef: { current: new Set<number>() },
			lastLiveRef: { current: 0 },
		};
		startRoomActionsRun(roomKey(B, "r1"), refs, io);
		expect(asked).toEqual([[B, "r1"]]);
		resolve([]);
		await new Promise((r) => setTimeout(r, 0));
		const row = (id: number, daemon: string) => ({
			payload: {
				id,
				harnessId: "h1",
				roomId: "r1",
				timestampMs: id,
				kind: "tool_call",
				payload: "{}",
				source: null,
				daemon,
			},
		});
		handler?.(row(1, A));
		handler?.(row(2, B));
		expect((views[views.length - 1] ?? emptyRows()).rows.map((r) => r.id)).toEqual([2]);
	});
});

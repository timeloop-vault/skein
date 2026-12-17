import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("./frontendLog.ts", () => ({ logBoth: vi.fn(), logToRust: vi.fn() }));

import { asDaemonId } from "./daemonKeys.ts";
import { harnessActivity } from "./harnessActivity.ts";
import {
	applySnapshot,
	applyUpdate,
	type MirrorDeps,
	type PhaseUpdate,
	phaseMirror,
	resetPhaseMirror,
	resetPhaseMirrorStart,
	startPhaseMirror,
} from "./phaseMirror.ts";
import {
	hk,
	phaseUpdate,
	subagentEntry,
	taskEntry,
	transitionOf,
	wireActivity,
} from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

// #986: two daemons can hold a harness with the same id; the mirror keeps them apart.

const A = TEST_DAEMON;
const B = asDaemonId("d-other");
const keyA = hk("same", A);
const keyB = hk("same", B);

beforeEach(() => {
	resetPhaseMirror();
	resetPhaseMirrorStart();
});

describe("phase mirror, two daemons with the same harness id", () => {
	it("holds separate records, subagent lists and task lists", () => {
		applyUpdate(
			phaseUpdate("same", {
				daemon: A,
				view: wireActivity("running"),
				subagents: [subagentEntry("sa")],
				backgroundTasks: [taskEntry("ta")],
			}),
		);
		applyUpdate(
			phaseUpdate("same", {
				daemon: B,
				view: wireActivity("waiting"),
				subagents: [subagentEntry("sb1"), subagentEntry("sb2")],
				backgroundTasks: [taskEntry("tb")],
			}),
		);
		expect(harnessActivity.get(keyA)?.phase).toBe("running");
		expect(harnessActivity.get(keyB)?.phase).toBe("waiting");
		expect(phaseMirror.subagents(keyA).map((s) => s.agentId)).toEqual(["sa"]);
		expect(phaseMirror.subagents(keyB)).toHaveLength(2);
		expect(phaseMirror.backgroundTasks(keyA).map((t) => t.taskId)).toEqual(["ta"]);
		expect(phaseMirror.backgroundTasks(keyB).map((t) => t.taskId)).toEqual(["tb"]);
		expect(phaseMirror.ids().sort()).toEqual([keyA, keyB].sort());
	});

	it("applies a lower seq from one daemon after a high seq from the other", () => {
		applyUpdate(phaseUpdate("same", { daemon: A, seq: 1000, view: wireActivity("running") }));
		expect(
			applyUpdate(phaseUpdate("same", { daemon: B, seq: 3, view: wireActivity("waiting") })),
		).toBe(true);
		expect(harnessActivity.get(keyB)?.phase).toBe("waiting");
		// Each key still has its own watermark.
		expect(
			applyUpdate(phaseUpdate("same", { daemon: A, seq: 999, view: wireActivity("waiting") })),
		).toBe(false);
		expect(harnessActivity.get(keyA)?.phase).toBe("running");
	});

	it("keeps both keys in the permission set, separately", () => {
		applyUpdate(phaseUpdate("same", { daemon: A, view: wireActivity("permission") }));
		applyUpdate(phaseUpdate("same", { daemon: B, view: wireActivity("permission") }));
		expect([...phaseMirror.permissionIds()].sort()).toEqual([keyA, keyB].sort());
		applyUpdate(phaseUpdate("same", { daemon: A, view: wireActivity("running") }));
		expect([...phaseMirror.permissionIds()]).toEqual([keyB]);
	});

	it("does not fire a listener of one key for the other daemon's update", () => {
		const fired: string[] = [];
		phaseMirror.subscribe(keyA, () => fired.push("harness"));
		phaseMirror.subscribeSubagents(keyA, () => fired.push("subagents"));
		phaseMirror.subscribeTasks(keyA, () => fired.push("tasks"));
		applyUpdate(
			phaseUpdate("same", {
				daemon: B,
				view: wireActivity("running"),
				subagents: [subagentEntry("s")],
				backgroundTasks: [taskEntry("t")],
			}),
		);
		expect(fired).toEqual([]);
		applyUpdate(phaseUpdate("same", { daemon: A, view: wireActivity("running") }));
		expect(fired).toEqual(["harness"]);
	});

	it("names the transition's harness by key", () => {
		const seen: string[] = [];
		phaseMirror.subscribeTransitions((key, from, to) => seen.push(`${key}:${from}>${to}`));
		applyUpdate(
			phaseUpdate("same", {
				daemon: B,
				transitions: [transitionOf("same", "spawning", "running")],
			}),
		);
		expect(seen).toEqual([`${keyB}:spawning>running`]);
	});

	it("takes unreported overdue tasks per key", () => {
		const overdue = taskEntry("t", { overdue: true });
		applyUpdate(phaseUpdate("same", { daemon: A, backgroundTasks: [overdue] }));
		applyUpdate(phaseUpdate("same", { daemon: B, backgroundTasks: [overdue] }));
		expect(phaseMirror.takeUnreportedOverdue(keyA)).toBe(1);
		expect(phaseMirror.takeUnreportedOverdue(keyA)).toBe(0);
		expect(phaseMirror.takeUnreportedOverdue(keyB)).toBe(1);
	});

	it("applies a snapshot for one daemon without touching the other", () => {
		applyUpdate(
			phaseUpdate("same", {
				daemon: B,
				view: wireActivity("running"),
				subagents: [subagentEntry("sb")],
			}),
		);
		applyUpdate(phaseUpdate("only-a", { daemon: A, view: wireActivity("running") }));
		// A's snapshot no longer lists "only-a" and says "same" is waiting.
		applySnapshot(A, [phaseUpdate("same", { view: wireActivity("waiting") })]);
		expect(harnessActivity.get(keyA)?.phase).toBe("waiting");
		expect(harnessActivity.get(keyB)?.phase).toBe("running");
		expect(phaseMirror.subagents(keyB).map((s) => s.agentId)).toEqual(["sb"]);
		// A snapshot tags its updates with the given daemon whatever they say.
		applySnapshot(B, [phaseUpdate("same", { daemon: A, view: wireActivity("idle") })]);
		expect(harnessActivity.get(keyB)?.phase).toBe("idle");
		expect(harnessActivity.get(keyA)?.phase).toBe("waiting");
	});

	it("drops an update with no daemon, with one warning", () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const u: PhaseUpdate = { ...phaseUpdate("same", { view: wireActivity("running") }) };
		delete u.daemon;
		expect(applyUpdate(u)).toBe(false);
		expect(warn).toHaveBeenCalledTimes(1);
		expect(phaseMirror.ids()).toEqual([]);
		warn.mockRestore();
	});
});

describe("startPhaseMirror with another daemon's events", () => {
	it("compares buffered events with the local snapshot only for the local daemon", async () => {
		let emit: (u: PhaseUpdate) => void = () => {};
		const localSnap = [phaseUpdate("same", { seq: 500, view: wireActivity("waiting") })];
		const deps: MirrorDeps = {
			listen: async (cb) => {
				emit = cb;
				return () => {};
			},
			snapshot: async () => {
				// Buffered while the snapshot is in flight: B's seq is far below the
				// local snapshot's, which says nothing about B's own counter.
				emit(phaseUpdate("same", { daemon: B, seq: 7, view: wireActivity("running") }));
				// And one the local snapshot already covers.
				emit(phaseUpdate("covered", { daemon: A, seq: 400, view: wireActivity("running") }));
				return localSnap;
			},
			localDaemon: async () => A,
			delay: async () => {},
			log: () => {},
		};
		await startPhaseMirror(deps);
		expect(harnessActivity.get(keyA)?.phase).toBe("waiting");
		expect(harnessActivity.get(keyB)?.phase).toBe("running");
		expect(harnessActivity.get(hk("covered", A))).toBeNull();
	});
});

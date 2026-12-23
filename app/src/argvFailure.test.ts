import { describe, expect, it } from "vitest";
import {
	ArgvPrepareError,
	argvFailureToast,
	daemonRefusalReason,
	prepareOrThrow,
	reportActionFailure,
	reportArgvFailure,
	reportRoomCommandFailure,
	reportTitledNotice,
	setArgvFailureSink,
} from "./argvFailure.ts";
import { roomKey } from "./daemonKeys.ts";
import { TEST_DAEMON } from "./testDaemon.ts";
import type { NewToast } from "./toastStack.ts";

const R = roomKey(TEST_DAEMON, "r");

describe("argvFailure (#730)", () => {
	it("prepareOrThrow rethrows a rejection as an ArgvPrepareError", async () => {
		await expect(
			prepareOrThrow("x", async () => {
				throw new Error("boom");
			}),
		).rejects.toBeInstanceOf(ArgvPrepareError);
		expect(await prepareOrThrow("x", async () => 7)).toBe(7);
	});

	it("builds an info toast naming the refused action", () => {
		const t = argvFailureToast("reopen the room", { key: R, name: "room" }, undefined, 1, 0.5);
		expect(t).toMatchObject({ room: R, harness: null, state: "info" });
		expect(t.message).toBe("Can't reopen the room: couldn't prepare the harness command");
	});

	it("words a daemon room-command failure with the reason", () => {
		expect(daemonRefusalReason(new Error("not_found: no such room"))).toBe(
			"the daemon refused: not_found: no such room",
		);
		expect(daemonRefusalReason(new Error(" "))).toBe("the daemon refused or could not be reached");
		const got: NewToast[] = [];
		setArgvFailureSink((t) => got.push(t));
		const quiet = console.error;
		console.error = () => {};
		try {
			reportRoomCommandFailure("reopen the room", new Error("link down"), { key: R, name: "n" });
		} finally {
			console.error = quiet;
			setArgvFailureSink(null);
		}
		expect(got[0]?.message).toBe("Can't reopen the room: the daemon refused: link down");
		expect(
			daemonRefusalReason(new Error("the daemon refused unarchiveRoom: not_found: no such room")),
		).toBe("the daemon refused: not_found: no such room");
	});

	it("words a non-refusal failure without the daemon prefix", () => {
		const got: NewToast[] = [];
		setArgvFailureSink((t) => got.push(t));
		const quiet = console.error;
		console.error = () => {};
		try {
			reportActionFailure("add the harness", "the new harness did not appear in time", {
				key: R,
				name: "n",
			});
		} finally {
			console.error = quiet;
			setArgvFailureSink(null);
		}
		expect(got[0]?.message).toBe("Can't add the harness: the new harness did not appear in time");
	});

	it("reports through the sink, and only when there is a room", () => {
		const got: NewToast[] = [];
		setArgvFailureSink((t) => got.push(t));
		const quiet = console.error;
		console.error = () => {};
		try {
			reportArgvFailure("create the room", new Error("x"), undefined);
			reportArgvFailure("add the harness", new Error("x"), { key: R, name: "n" });
		} finally {
			console.error = quiet;
			setArgvFailureSink(null);
		}
		expect(got).toHaveLength(1);
	});

	it("titles a room notice by the room, with no harness to name (#449)", () => {
		const got: NewToast[] = [];
		setArgvFailureSink((t) => got.push(t));
		const quiet = console.info;
		console.info = () => {};
		try {
			reportTitledNotice("demo-two", "Room is ready", R);
		} finally {
			console.info = quiet;
			setArgvFailureSink(null);
		}
		expect(got[0]).toMatchObject({
			room: R,
			harness: null,
			roomName: "demo-two",
			message: "Room is ready",
			plain: true,
		});
	});
});

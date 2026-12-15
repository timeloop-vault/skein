import { describe, expect, it } from "vitest";
import { TRANSITION_SOURCE } from "./harnessActivityTypes.ts";
import {
	classifyTransition,
	dropToastsFor,
	isNotifiable,
	osNotificationLabel,
	pendingPatch,
	toastState,
} from "./harnessNotifyLogic.ts";
import type { ToastEntry } from "./toastStack.ts";
import type { Room } from "./types.ts";

const room = (pending: number): Room =>
	({
		id: "r1",
		harnesses: [
			{ id: "h1", pendingNotifications: pending },
			{ id: "h2", pendingNotifications: 0 },
		],
	}) as unknown as Room;

describe("isNotifiable", () => {
	it("excludes spawning -> waiting", () => {
		expect(isNotifiable(classifyTransition("spawning", "waiting"))).toBe(false);
	});
	it("includes running -> waiting, any -> permission, running -> idle", () => {
		expect(isNotifiable(classifyTransition("running", "waiting"))).toBe(true);
		expect(isNotifiable(classifyTransition("spawning", "permission"))).toBe(true);
		expect(isNotifiable(classifyTransition("running", "idle"))).toBe(true);
		expect(isNotifiable(classifyTransition("idle", "running"))).toBe(false);
	});
});

describe("isNotifiable source (#175)", () => {
	it("never notifies for the opencode reconnect baseline, still does for a real idle", () => {
		const c = classifyTransition("running", "waiting");
		expect(isNotifiable(c, TRANSITION_SOURCE.L2c2OpencodeBaseline)).toBe(false);
		expect(isNotifiable(c, TRANSITION_SOURCE.L2c2OpencodeIdle)).toBe(true);
	});
});

describe("toastState / osNotificationLabel", () => {
	it("maps phases", () => {
		expect(toastState("waiting")).toBe("waiting");
		expect(toastState("permission")).toBe("permission");
		expect(toastState("idle")).toBe("idle");
		expect(toastState("exited")).toBe("exited");
	});
	it("words a question as a question, not a permission (#912)", () => {
		expect(osNotificationLabel("permission", null, null, "AskUserQuestion", true)).toBe(
			"has a question",
		);
		expect(osNotificationLabel("permission", null, "a", "AskUserQuestion", true)).toBe(
			"has a question (a)",
		);
		expect(osNotificationLabel("waiting", null, null, null, true)).toBe("has a question");
		expect(osNotificationLabel("permission", null, null, "Bash", false)).toBe(
			"needs permission (Bash)",
		);
		expect(osNotificationLabel("idle", null, null, null, true)).toBe("idle");
	});
	it("words permission and delegation notes", () => {
		expect(osNotificationLabel("permission", null, "a", "Bash")).toBe(
			"needs permission (a · Bash)",
		);
		expect(osNotificationLabel("permission", null, null, null)).toBe("needs permission");
		expect(osNotificationLabel("waiting", "2 done", null, null)).toBe("waiting (2 done)");
		expect(osNotificationLabel("idle", "x", null, null)).toBe("idle");
	});
});

describe("pendingPatch", () => {
	it("sets a badge that is 0", () => {
		expect(pendingPatch([room(0)], "h1", 1)).toEqual({
			roomId: "r1",
			harnessId: "h1",
			fields: { pendingNotifications: 1 },
		});
	});
	it("sends nothing when the badge is already set", () => {
		expect(pendingPatch([room(1)], "h1", 1)).toBeNull();
		expect(pendingPatch([room(3)], "h1", 1)).toBeNull();
	});
	it("clears a set badge with 0, not a removed key", () => {
		expect(pendingPatch([room(1)], "h1", 0, "r1")?.fields).toEqual({ pendingNotifications: 0 });
	});
	it("sends nothing when there is nothing to clear", () => {
		expect(pendingPatch([room(0)], "h1", 0, "r1")).toBeNull();
	});
	it("sends nothing for an unknown harness or a mismatched room", () => {
		expect(pendingPatch([room(1)], "nope", 0)).toBeNull();
		expect(pendingPatch([room(1)], "h1", 0, "other")).toBeNull();
	});
});

describe("dropToastsFor", () => {
	const t = (roomId: string, harnessId: string) =>
		({ id: harnessId, roomId, harnessId }) as ToastEntry;
	it("returns same array when nothing matches", () => {
		const prev = [t("r1", "h1")];
		expect(dropToastsFor(prev, "r1", "h2")).toBe(prev);
		expect(dropToastsFor(prev, "r1", "h1")).toEqual([]);
	});
});

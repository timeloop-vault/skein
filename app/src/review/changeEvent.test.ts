import { describe, expect, it } from "vitest";
import { asDaemonId, roomKey } from "../daemonKeys.ts";
import { reviewChangedFor } from "./changeEvent.ts";

const A = asDaemonId("d-a");
const B = asDaemonId("d-b");

describe("reviewChangedFor", () => {
	it("matches the room on its own daemon", () => {
		expect(reviewChangedFor({ daemon: A, roomId: "r1" }, roomKey(A, "r1"))).toBe(true);
	});
	it("an event for daemon B does not refresh daemon A's room of the same id", () => {
		expect(reviewChangedFor({ daemon: B, roomId: "r1" }, roomKey(A, "r1"))).toBe(false);
	});
	it("a different room on the same daemon does not match", () => {
		expect(reviewChangedFor({ daemon: A, roomId: "r2" }, roomKey(A, "r1"))).toBe(false);
	});
	it("an event without a daemon matches nothing", () => {
		expect(reviewChangedFor({ roomId: "r1" }, roomKey(A, "r1"))).toBe(false);
	});
});

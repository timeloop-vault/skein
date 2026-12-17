import { describe, expect, it } from "vitest";
import { completeArgs } from "./agentRequestsShared.ts";

describe("completeArgs", () => {
	it("echoes the daemon of the request", () => {
		expect(completeArgs("r1", { a: 1 }, undefined, "d-1")).toEqual({
			id: "r1",
			ok: { a: 1 },
			error: null,
			daemon: "d-1",
		});
	});

	it("sends null for the local daemon", () => {
		expect(completeArgs("r1", undefined, "boom", undefined).daemon).toBeNull();
		expect(completeArgs("r1", undefined, "boom", null).error).toBe("boom");
	});
});

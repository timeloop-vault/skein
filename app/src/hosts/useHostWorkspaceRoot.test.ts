import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import { rootError, rootFor, rootState } from "./useHostWorkspaceRoot.ts";

const a = "a" as DaemonId;
const b = "b" as DaemonId;

describe("host workspace root state", () => {
	it("maps a list with a root, and one without", () => {
		const base = { entries: [], truncated: false };
		expect(rootState({ ...base, root: "/ws" })).toEqual({ kind: "root", root: "/ws" });
		expect(rootState({ ...base, root: null })).toEqual({ kind: "none" });
	});

	it("maps an error to its message", () => {
		expect(rootError(new Error("down"))).toEqual({ kind: "error", message: "down" });
		expect(rootError("refused")).toEqual({ kind: "error", message: "refused" });
	});

	it("is not applicable without a daemon", () => {
		expect(rootFor(null, { daemon: a, state: { kind: "none" } })).toEqual({ kind: "na" });
	});

	it("reads an answer for another daemon as loading", () => {
		const answer = { daemon: a, state: { kind: "root", root: "/ws" } } as const;
		expect(rootFor(a, answer)).toEqual({ kind: "root", root: "/ws" });
		expect(rootFor(b, answer)).toEqual({ kind: "loading" });
		expect(rootFor(a, null)).toEqual({ kind: "loading" });
	});
});

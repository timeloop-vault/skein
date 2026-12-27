import { describe, expect, it } from "vitest";
import type { HostView } from "../hosts/types.ts";
import {
	hiddenText,
	hostInSentence,
	loadSequence,
	originText,
	removedText,
	removeFailure,
	sortFolders,
	type TrustedFolder,
	trustedAtText,
	trustedErrorText,
	UNSUPPORTED_TEXT,
	unreachableHosts,
} from "./trustedFoldersModel.ts";

const folder = (name: string, trustedAtMs: number): TrustedFolder => ({
	key: name,
	folder: name,
	trustedAtMs,
	origin: "local",
});

describe("trusted folders model", () => {
	it("sorts newest first, then by path, without touching the input", () => {
		const input = [folder("/b", 1), folder("/c", 2), folder("/a", 1)];
		expect(sortFolders(input).map((f) => f.folder)).toEqual(["/c", "/a", "/b"]);
		expect(input[0]?.folder).toBe("/b");
	});

	it("words the date, the origin and the hidden count", () => {
		expect(trustedAtText(new Date(2026, 0, 5, 9, 7).getTime())).toBe("2026-01-05 09:07");
		expect(originText("local")).toBe("Answered on the host");
		expect(originText("remote")).toBe("Answered from a paired client");
		expect(hiddenText(0)).toBeNull();
		expect(hiddenText(1)).toMatch(/^1 more trusted folder is outside/);
		expect(hiddenText(3)).toMatch(/^3 more trusted folders are outside/);
	});

	it("classifies errors", () => {
		expect(trustedErrorText("store_failed: disk full")).toBe("store_failed: disk full");
		expect(
			trustedErrorText("malformed request: unknown variant `trustedFolders`, expected one of"),
		).toBe(UNSUPPORTED_TEXT);
		expect(trustedErrorText(new Error("malformed request: missing field `key`"))).toBe(
			"malformed request: missing field `key`",
		);
	});

	it("tells a folder that is already gone from another failed removal", () => {
		expect(removeFailure("unknown_folder: it is gone")).toEqual({ kind: "gone" });
		expect(removeFailure(new Error("store_failed: disk full"))).toEqual({
			kind: "error",
			message: "store_failed: disk full",
		});
		expect(removeFailure("malformed request: unknown variant `x`")).toEqual({
			kind: "error",
			message: UNSUPPORTED_TEXT,
		});
	});

	it("lets only the newest load land", () => {
		const begin = loadSequence();
		const first = begin();
		expect(first()).toBe(true);
		const second = begin();
		expect(first()).toBe(false);
		expect(second()).toBe(true);
	});

	it("lower-cases only this computer's name mid-sentence", () => {
		expect(hostInSentence(true, "This computer")).toBe("this computer");
		expect(hostInSentence(false, "This Box")).toBe("This Box");
		expect(removedText("/a")).toBe("Removed /a from the trusted folders.");
	});

	it("lists only enabled hosts that are not connected", () => {
		const host = (name: string, enabled: boolean, state: HostView["state"]) =>
			({ daemonId: name, name, enabled, state }) as HostView;
		const lines = unreachableHosts([
			host("up", true, { state: "connected" } as HostView["state"]),
			host("off", false, null),
			host("gone", true, null),
			host("old", true, { state: "mismatch", kind: "protocol", daemon: "1", app: "2" }),
		]);
		expect(lines.map((l) => l.daemonId)).toEqual(["gone", "old"]);
		expect(lines[0]?.text).toBe("gone: not connected. Its trusted folders cannot be shown.");
		expect(lines[1]?.text).toContain("old: version mismatch.");
		expect(lines[1]?.text).toContain("skeind update");
	});
});

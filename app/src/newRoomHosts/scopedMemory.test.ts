import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import { defaultsFor, type FolderDefaults, rememberFolder } from "../prefs.ts";
import {
	type HostedNewRoomMemory,
	memoryForDaemon,
	rememberForDaemon,
	withMemoryForDaemon,
} from "./scopedMemory.ts";

const L = "local" as DaemonId;
const A = "a" as DaemonId;
const B = "b" as DaemonId;

const fd = (baseBranch: string): FolderDefaults => ({
	baseBranch,
	harness: "claude",
	branchMode: "current",
	lastUsed: 1,
});

const base: HostedNewRoomMemory = {
	last: "/l",
	folders: { "/l": fd("main") },
	hosts: { [B]: { last: "/b", folders: { "/b": fd("dev") } } },
};

describe("memoryForDaemon", () => {
	it("gives the local daemon (or null, or unknown local) the top level", () => {
		for (const d of [L, null]) {
			expect(memoryForDaemon(base, d, L)).toEqual({ last: "/l", folders: base.folders });
		}
		expect(memoryForDaemon(base, A, null)).toEqual({ last: "/l", folders: base.folders });
	});

	it("gives a remote its own entry or an empty memory", () => {
		expect(memoryForDaemon(base, B, L).last).toBe("/b");
		expect(memoryForDaemon(base, A, L)).toEqual({ last: null, folders: {} });
		expect(memoryForDaemon({ last: null, folders: {} }, A, L)).toEqual({ last: null, folders: {} });
	});

	it("works with the prefs helpers unchanged", () => {
		expect(defaultsFor(memoryForDaemon(base, B, L), "/b")?.baseBranch).toBe("dev");
		expect(defaultsFor(memoryForDaemon(base, B, L), "/l")).toBeUndefined();
	});
});

describe("withMemoryForDaemon", () => {
	it("writing a remote leaves local and other hosts identical", () => {
		const scoped = rememberFolder(memoryForDaemon(base, A, L), "/x", {
			baseBranch: "main",
			harness: "claude",
			branchMode: "current",
		});
		const next = withMemoryForDaemon(base, A, L, scoped);
		expect(next).not.toBe(base);
		expect(next.last).toBe(base.last);
		expect(next.folders).toBe(base.folders);
		expect(next.hosts?.[B]).toBe(base.hosts?.[B]);
		expect(next.hosts?.[A]?.last).toBe("/x");
		expect(base.hosts?.[A]).toBeUndefined();
	});

	it("writing local leaves hosts identical", () => {
		const next = withMemoryForDaemon(base, L, L, { last: "/n", folders: {} });
		expect(next.last).toBe("/n");
		expect(next.folders).toEqual({});
		expect(next.hosts).toBe(base.hosts);
		expect(base.last).toBe("/l");
	});

	it("round-trips", () => {
		const m = memoryForDaemon(base, B, L);
		expect(withMemoryForDaemon(base, B, L, m)).toEqual(base);
	});
});

describe("rememberForDaemon", () => {
	const d = { baseBranch: "main", harness: "claude", branchMode: "current" } as const;

	it("remembering on host A leaves local and host B identical", () => {
		const next = rememberForDaemon(base, A, L, "/x", d);
		expect(next.last).toBe(base.last);
		expect(next.folders).toBe(base.folders);
		expect(next.hosts?.[B]).toBe(base.hosts?.[B]);
		expect(defaultsFor(memoryForDaemon(next, A, L), "/x")?.baseBranch).toBe("main");
	});

	it("the same path on another host or local is not seen", () => {
		const next = rememberForDaemon(base, A, L, "/l", d);
		expect(defaultsFor(memoryForDaemon(next, A, L), "/l")?.baseBranch).toBe("main");
		expect(defaultsFor(memoryForDaemon(next, B, L), "/l")).toBeUndefined();
		expect(next.folders["/l"]).toBe(base.folders["/l"]);
		expect(defaultsFor(memoryForDaemon(base, A, L), "/l")).toBeUndefined();
	});

	it("remembering local keeps the hosts", () => {
		const next = rememberForDaemon(base, null, L, "/y", d);
		expect(next.hosts).toBe(base.hosts);
		expect(next.last).toBe("/y");
	});
});

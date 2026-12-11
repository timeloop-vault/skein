import { beforeEach, describe, expect, it } from "vitest";
import {
	mountKeyWithGen,
	needsShellRespawn,
	requestShellRespawn,
	resetShellRespawn,
	shellRespawnGen,
	takeShellRespawn,
} from "./shellRespawn.ts";
import type { Harness } from "./types.ts";

const SH = ["pwsh", "-NoLogo"];
const h = (launch: Harness["launch"]): Pick<Harness, "id" | "restartGen" | "launch"> =>
	launch ? { id: "h1", launch } : { id: "h1" };

beforeEach(() => resetShellRespawn());

describe("needsShellRespawn", () => {
	it("is true when the same shell launch is already stored", () => {
		expect(needsShellRespawn(h({ mode: "shell", argv: SH }), SH)).toBe(true);
	});
	it("is false for a tool launch or an absent launch", () => {
		expect(needsShellRespawn(h({ mode: "tool" }), SH)).toBe(false);
		expect(needsShellRespawn(h(undefined), SH)).toBe(false);
	});
	it("is false for a different shell argv", () => {
		expect(needsShellRespawn(h({ mode: "shell", argv: ["bash"] }), SH)).toBe(false);
	});
});

describe("shell respawn requests", () => {
	it("are consumed once", () => {
		requestShellRespawn("h1", SH);
		expect(takeShellRespawn("h1")).toEqual(SH);
		expect(takeShellRespawn("h1")).toBeUndefined();
	});
	it("bump the gen on each request (exit, Enter, exit, Enter)", () => {
		expect(shellRespawnGen("h1")).toBe(0);
		requestShellRespawn("h1", SH);
		const k1 = mountKeyWithGen("h1:0:tool", shellRespawnGen("h1"));
		takeShellRespawn("h1");
		requestShellRespawn("h1", SH);
		const k2 = mountKeyWithGen("h1:0:tool", shellRespawnGen("h1"));
		expect(shellRespawnGen("h1")).toBe(2);
		expect(k1).not.toBe(k2);
		expect(takeShellRespawn("h1")).toEqual(SH);
	});
	it("ignore a second request while one is pending (double Enter)", () => {
		requestShellRespawn("h1", SH);
		requestShellRespawn("h1", SH);
		expect(shellRespawnGen("h1")).toBe(1);
	});
	it("leave the key untouched at gen 0 and keep the gen after a take", () => {
		expect(mountKeyWithGen("k", 0)).toBe("k");
		requestShellRespawn("h1", SH);
		takeShellRespawn("h1");
		expect(shellRespawnGen("h1")).toBe(1);
	});
});

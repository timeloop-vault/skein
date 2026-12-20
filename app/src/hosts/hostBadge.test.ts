import { describe, expect, it } from "vitest";
import { asDaemonId } from "../daemonKeys.ts";
import { hostBadgeText } from "./hostBadge.ts";

const LOCAL = asDaemonId("local");
const A = asDaemonId("a");
const names: Record<string, string> = { a: "Build box", b: "  " };
const hostName = (d: string) => names[d] ?? d;

describe("hostBadgeText", () => {
	it.each([
		["local room", LOCAL, "local", null],
		["remote room", A, "local", "Build box"],
		["remote room, blank name falls back to the id", asDaemonId("b"), "local", "b"],
		["local id unknown at boot", A, null, null],
	])("%s", (_label, daemon, local, expected) => {
		expect(hostBadgeText(daemon, local, hostName)).toBe(expected);
	});
});

import { afterEach, describe, expect, it, vi } from "vitest";
import { appendToast, type ToastEntry } from "../toastStack.ts";
import {
	type PeerChange,
	type PeersChanged,
	parsePeersChanged,
	peersNotice,
	peersToast,
} from "./peersChanged.ts";

const wire = { daemon: "a", daemonId: "b", label: "Box", change: "linked" };

describe("parsePeersChanged", () => {
	it("reads a payload, with and without state and reason", () => {
		expect(parsePeersChanged(wire)).toEqual(wire);
		const full = { ...wire, change: "state", state: "refused", reason: "revoked" };
		expect(parsePeersChanged(full)).toEqual(full);
		expect(parsePeersChanged({ ...wire, state: null, reason: null })).toEqual(wire);
	});

	it.each([
		["not an object", "x"],
		["null", null],
		["no daemon", { ...wire, daemon: undefined }],
		["empty daemon", { ...wire, daemon: "" }],
		["no daemonId", { ...wire, daemonId: 1 }],
		["empty daemonId", { ...wire, daemonId: "" }],
		["no label", { ...wire, label: undefined }],
		["unknown change", { ...wire, change: "exploded" }],
		["unknown state", { ...wire, state: "sideways" }],
		["bad reason", { ...wire, reason: 4 }],
	])("rejects %s", (_name, raw) => {
		expect(parsePeersChanged(raw)).toBeNull();
	});
});

const names: Record<string, string> = { b: "Box", c: "Cellar" };
const notice = (over: Partial<PeersChanged>, localId: string | null = "a") =>
	peersNotice(
		{ daemon: "a", daemonId: "b", label: "Box", change: "linked", ...over },
		localId,
		(id) => names[id],
	);

describe("peersNotice from this computer", () => {
	it.each<[PeerChange, string]>([
		["linked", "This computer is now linked to Box."],
		["unlinked", "The link to Box was removed."],
		["paused", "The link to Box is paused."],
		["resumed", "The link to Box is on again."],
		["roomsOn", "Box is now allowed to start agents on this computer. This has no effect yet."],
		["roomsOff", "Box can no longer start agents on this computer."],
		["minted", "Box can now connect to this computer with a link credential."],
		["revoked", "The link credential of Box on this computer was revoked."],
	])("%s", (change, text) => {
		expect(notice({ change })).toBe(text);
	});

	it("tells a state only when refused or incompatible", () => {
		for (const state of ["connecting", "live", "offline", "paused"] as const) {
			expect(notice({ change: "state", state })).toBeNull();
		}
		expect(notice({ change: "state" })).toBeNull();
		expect(notice({ change: "state", state: "refused", reason: "revoked" })).toBe(
			"The link to Box was refused. The link was revoked on the host. Link again.",
		);
		expect(notice({ change: "state", state: "incompatible" })).toContain("different Skein");
	});
});

describe("peersNotice from a host", () => {
	it.each<[PeerChange, string | null]>([
		["roomsOn", "This computer is now allowed to start agents on Box. This has no effect yet."],
		["roomsOff", "This computer can no longer start agents on Box."],
		["linked", null],
		["unlinked", null],
		["paused", null],
		["resumed", null],
		["minted", null],
		["revoked", null],
		["state", null],
	])("about this computer: %s", (change, text) => {
		expect(notice({ daemon: "b", daemonId: "a", label: "Laptop", change })).toBe(text);
	});

	it.each<[PeerChange, string | null]>([
		["minted", "Cellar can now connect to Box with a link credential."],
		["revoked", "The link credential of Cellar on Box was revoked."],
		["roomsOn", "Cellar is now allowed to start agents on Box. This has no effect yet."],
		["roomsOff", "Cellar can no longer start agents on Box."],
		["linked", "Box is now linked to Cellar."],
		["unlinked", "Box removed its link to Cellar."],
		["paused", null],
		["resumed", null],
		["state", null],
	])("about another daemon: %s", (change, text) => {
		expect(notice({ daemon: "b", daemonId: "c", label: "Cellar", change })).toBe(text);
	});

	it("names an unknown host generically", () => {
		expect(notice({ daemon: "z", daemonId: "c", label: "C", change: "roomsOn" })).toContain(
			"on a remote host.",
		);
	});
});

describe("peersNotice names and unknown local id", () => {
	afterEach(() => vi.restoreAllMocks());

	it("trims and caps a label, and falls back when it is blank", () => {
		const of = (label: string) => notice({ daemonId: "z", label });
		expect(of("  Mac  ")).toBe("This computer is now linked to Mac.");
		expect(of("x".repeat(100))).toBe(`This computer is now linked to ${"x".repeat(64)}.`);
		expect(of(" ")).toBe("This computer is now linked to another computer.");
	});

	it("names a paired host as the host list does, not by the label", () => {
		expect(notice({ label: "Old name" })).toBe("This computer is now linked to Box.");
		expect(notice({ daemon: "b", daemonId: "c", label: "Old name" })).toContain("Cellar");
	});

	it("gives nothing and warns once while the local id is unknown", () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		expect(notice({ change: "roomsOn" }, null)).toBeNull();
		expect(warn).toHaveBeenCalledTimes(1);
	});
});

describe("peersToast", () => {
	const toast = (over: Partial<PeersChanged>, id = "t") =>
		peersToast(
			{ daemon: "a", daemonId: "b", label: "Box", change: "linked", ...over },
			"a",
			() => {
				return "Box";
			},
			id,
		);
	const push = (stack: ToastEntry[], over: Partial<PeersChanged>, id: string) => {
		const t = toast(over, id);
		return t ? appendToast(stack, t, 1_000) : stack;
	};

	it("is sticky for every rooms-on notice, one per machine and direction", () => {
		const keys = [
			toast({ change: "roomsOn" }),
			toast({ change: "roomsOn", daemon: "b", daemonId: "a" }),
			toast({ change: "roomsOn", daemon: "b", daemonId: "c" }),
			toast({ change: "roomsOn", daemonId: "c" }),
		].map((t) => t?.stickyKey);
		expect(keys).not.toContain(undefined);
		expect(new Set(keys).size).toBe(4);
	});

	it("ends two rooms-on of one host with different labels as one notice", () => {
		let stack = push([], { change: "roomsOn", label: "Box" }, "1");
		stack = push(stack, { change: "roomsOn", label: "Minted name" }, "2");
		expect(stack).toHaveLength(1);
		expect(stack[0]?.message).toBe(
			"Box is now allowed to start agents on this computer. This has no effect yet.",
		);
	});

	it("keeps every other notice on the timer", () => {
		for (const change of ["linked", "unlinked", "roomsOff", "minted", "revoked"] as const) {
			expect(toast({ change })?.stickyKey).toBeUndefined();
		}
		expect(toast({ change: "state", state: "live" })).toBeNull();
	});

	it("replaces a repeated rooms-on and is left in place by rooms-off", () => {
		let stack = push([], { change: "roomsOn" }, "1");
		stack = push(stack, { change: "roomsOff" }, "2");
		stack = push(stack, { change: "roomsOn" }, "3");
		expect(stack.map((t) => t.id)).toEqual(["2", "3"]);
		stack = push(stack, { change: "roomsOff" }, "4");
		expect(stack.map((t) => t.id)).toEqual(["2", "3", "4"]);
		expect(stack[1]?.expiresAt).toBeNull();
	});
});

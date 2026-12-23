import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import { groupDimming, hostCardOf, roomSlots, tabDimming } from "./hostDimming.ts";
import type { HostCard, HostCardKind, HostPresence } from "./hostPresence.ts";

const d = (s: string) => s as DaemonId;
const KINDS: HostCardKind[] = [
	"connecting",
	"offline",
	"revoked",
	"needsUpdate",
	"newerThanApp",
	"certificateChanged",
	"deviceLimit",
	"wrongDaemon",
	"badEndpoint",
	"tlsSetup",
	"versionMismatch",
];
const card = (kind: HostCardKind): HostCard => ({
	kind,
	title: `T ${kind}`,
	body: "b",
	action: "none",
});
const presenceOf =
	(m: Record<string, HostPresence>) =>
	(daemon: DaemonId): HostPresence | null =>
		m[daemon] ?? null;
const name = (daemon: DaemonId) => `host-${daemon}`;

describe("hostCardOf", () => {
	it("is null for the local daemon, a live host and a hidden one", () => {
		const p = presenceOf({ live: { kind: "live" }, gone: { kind: "hidden" } });
		expect(hostCardOf({ daemon: d("local") }, p)).toBeNull();
		expect(hostCardOf({ daemon: d("live") }, p)).toBeNull();
		expect(hostCardOf({ daemon: d("gone") }, p)).toBeNull();
	});
	it.each(KINDS)("returns the card for %s", (kind) => {
		const p = presenceOf({ h: { kind: "dimmed", card: card(kind) } });
		expect(hostCardOf({ daemon: d("h") }, p)?.kind).toBe(kind);
	});
});

describe("roomSlots", () => {
	it("gives a normal room normal slots", () => {
		expect(roomSlots(null)).toEqual({ left: "normal", right: "normal" });
	});
	it.each(KINDS)("shows the host card and an empty right pane for %s", (kind) => {
		expect(roomSlots(card(kind))).toEqual({ left: "hostCard", right: "empty" });
	});
});

describe("tabDimming", () => {
	const p = presenceOf({ h: { kind: "dimmed", card: card("offline") }, ok: { kind: "live" } });
	it("never dims a local or live room", () => {
		expect(tabDimming({ daemon: d("local") }, p, name)).toBeNull();
		expect(tabDimming({ daemon: d("ok") }, p, name)).toBeNull();
	});
	it("titles a dimmed tab with the host and the card", () => {
		expect(tabDimming({ daemon: d("h") }, p, name)).toEqual({ title: "host-h: T offline" });
	});
});

describe("groupDimming", () => {
	const p = presenceOf({ h: { kind: "dimmed", card: card("offline") } });
	it("dims only when every room is dimmed", () => {
		expect(groupDimming([{ daemon: d("h") }, { daemon: d("h") }], p, name)).not.toBeNull();
		expect(groupDimming([{ daemon: d("h") }, { daemon: d("local") }], p, name)).toBeNull();
		expect(groupDimming([], p, name)).toBeNull();
	});
});

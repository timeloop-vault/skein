import { describe, expect, it } from "vitest";
import type { DaemonState, RefusedReason } from "../daemonState.ts";
import { type HostCardKind, hostPresence, hostsStatusSegment } from "./hostPresence.ts";
import type { HostView } from "./types.ts";

const host = (state: DaemonState | null, over: Partial<HostView> = {}): HostView => ({
	daemonId: "d1",
	name: "build box",
	address: "10.0.0.2",
	port: 7000,
	keyHash: "k",
	revokePending: false,
	deviceId: "dev",
	enabled: true,
	state,
	...over,
});

const card = (state: DaemonState | null) => {
	const p = hostPresence(host(state));
	if (p.kind !== "dimmed") throw new Error(`expected dimmed, got ${p.kind}`);
	return p.card;
};

describe("hostPresence by state", () => {
	it("connected is live", () => {
		const s = { state: "connected", instanceId: "i", build: "b", generation: 1 } as const;
		expect(hostPresence(host(s))).toEqual({ kind: "live" });
	});
	it("disabled is hidden whatever the state", () => {
		expect(hostPresence(host(null, { enabled: false }))).toEqual({ kind: "hidden" });
		expect(hostPresence(host({ state: "failed", message: "x" }, { enabled: false }))).toEqual({
			kind: "hidden",
		});
	});
	it("connecting, and enabled with no state, are connecting", () => {
		expect(card({ state: "connecting" }).kind).toBe("connecting");
		expect(card(null).kind).toBe("connecting");
		expect(card({ state: "connecting" }).action).toBe("none");
	});
	it("failed, reconnecting and stopped are offline and carry the detail", () => {
		const f = card({ state: "failed", message: "refused by peer" });
		expect(f.kind).toBe("offline");
		expect(f.title).toBe("Host offline");
		expect(f.body).toContain("build box cannot be reached. Skein retries by itself.");
		expect(f.body).not.toContain("refused by peer");
		expect(f.detail).toBe("refused by peer");
		expect("detail" in card({ state: "failed", message: "  " })).toBe(false);
		expect(f.action).toBe("retry");
		const r = card({ state: "reconnecting" });
		expect(r.kind).toBe("offline");
		expect(r.body).toBe("build box cannot be reached. Skein is reconnecting by itself.");
		expect(r.action).toBe("none");
		const st = card({ state: "stopped", reason: "update" });
		expect(st.kind).toBe("offline");
		expect(st.body).toBe("The connection to build box was stopped. Retry now connects again.");
		expect(st.detail).toBe("update");
		expect(st.body).not.toContain("retries by itself");
		expect(st.action).toBe("retry");
		expect(card({ state: "stopped", reason: "" }).body).toBe(
			"The connection to build box was stopped. Retry now connects again.",
		);
	});
});

describe("hostPresence refused reasons", () => {
	// Exhaustive: adding a RefusedReason without a row here fails to compile.
	const table: Record<RefusedReason, { kind: HostCardKind; action: "retry" | "openHosts" }> = {
		revoked: { kind: "revoked", action: "openHosts" },
		expired: { kind: "revoked", action: "openHosts" },
		unauthorized: { kind: "revoked", action: "openHosts" },
		noToken: { kind: "revoked", action: "openHosts" },
		keyMismatch: { kind: "certificateChanged", action: "openHosts" },
		deviceLimit: { kind: "deviceLimit", action: "retry" },
		wrongDaemon: { kind: "wrongDaemon", action: "openHosts" },
		badEndpoint: { kind: "badEndpoint", action: "openHosts" },
		tlsSetup: { kind: "tlsSetup", action: "retry" },
	};
	for (const [reason, want] of Object.entries(table) as [
		RefusedReason,
		(typeof table)[RefusedReason],
	][]) {
		it(`${reason}`, () => {
			const c = card({ state: "refused", reason, message: "m" });
			expect(c.kind).toBe(want.kind);
			expect(c.action).toBe(want.action);
			expect(c.title).not.toBe("");
			expect(c.body).toContain("build box");
		});
	}
	it("titles for the revoked family", () => {
		const t = (reason: RefusedReason) => card({ state: "refused", reason, message: "m" }).title;
		expect(t("revoked")).toBe("Access revoked");
		expect(t("expired")).toBe("Access expired");
		expect(t("noToken")).toBe("No token for this host");
	});
});

describe("hostPresence mismatch", () => {
	const mm = (daemon: string, app: string, kind: "protocol" | "build" = "protocol") =>
		card({ state: "mismatch", kind, daemon, app });
	it("older host needs update", () => {
		const c = mm("13", "14");
		expect(c.kind).toBe("needsUpdate");
		expect(c.title).toBe("Host needs update");
		expect(c.body).toContain("13");
		expect(c.body).toContain("14");
		expect(c.command).toBe("skeind update");
		expect(c.action).toBe("retry");
	});
	it("newer host is newer than the app", () => {
		const c = mm("15", "14");
		expect(c.kind).toBe("newerThanApp");
		expect(c.title).toBe("Host is newer than this app");
		expect(c.body).toContain("15");
		expect(c.body).toContain("14");
		expect(c.command).toBeUndefined();
	});
	it("build kind and unparseable numbers fall back", () => {
		expect(mm("a", "b", "build").kind).toBe("versionMismatch");
		expect(mm("x", "14").kind).toBe("versionMismatch");
		expect(mm("", "14").kind).toBe("versionMismatch");
		expect(mm("14", "14").command).toBeUndefined();
	});
});

describe("hostsStatusSegment", () => {
	const ok: DaemonState = { state: "connected", instanceId: "i", build: "b", generation: 1 };
	it("null with no hosts, all connected, disabled or connecting", () => {
		expect(hostsStatusSegment([])).toBeNull();
		expect(hostsStatusSegment([host(ok)])).toBeNull();
		expect(hostsStatusSegment([host(null, { enabled: false })])).toBeNull();
		expect(hostsStatusSegment([host({ state: "connecting" }), host(null)])).toBeNull();
	});
	it("one host names its short state", () => {
		expect(hostsStatusSegment([host({ state: "reconnecting" })])?.text).toBe("build box: offline");
		const r = host({ state: "refused", reason: "keyMismatch", message: "" });
		expect(hostsStatusSegment([r])?.text).toBe("build box: certificate changed");
		const d = host({ state: "refused", reason: "deviceLimit", message: "" });
		expect(hostsStatusSegment([d])?.text).toBe("build box: refused");
		const t = host({ state: "refused", reason: "tlsSetup", message: "" });
		expect(hostsStatusSegment([t])?.text).toBe("build box: refused");
	});
	it("several hosts count and list in the title", () => {
		const seg = hostsStatusSegment([
			host({ state: "failed", message: "x" }, { name: "a" }),
			host(ok, { name: "b" }),
			host({ state: "refused", reason: "revoked", message: "" }, { name: "c" }),
		]);
		expect(seg?.text).toBe("2 hosts not connected");
		expect(seg?.title).toBe("a: offline\nc: revoked");
	});
});

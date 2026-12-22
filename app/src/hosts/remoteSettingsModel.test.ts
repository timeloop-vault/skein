import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import type { SpawnSettings, SpawnSettingsPayload } from "../types.ts";
import {
	applySaved,
	defaultAgentsOf,
	type RemoteSettingsState,
	remoteSettingsView,
	withDaemon,
	withDefaultAgents,
} from "./remoteSettingsModel.ts";

const A = "a" as DaemonId;
const B = "b" as DaemonId;

const payload = (defaultAgents?: Record<string, string>): SpawnSettingsPayload => ({
	settings: { schema: 1, ...(defaultAgents ? { defaultAgents } : {}) } as SpawnSettings,
	degraded: null,
	settingsPath: "/x/settings.json",
});

describe("withDaemon", () => {
	it("adds nothing for the local daemon", () => {
		expect(withDaemon(null)).toBeUndefined();
		expect(withDaemon(null, { settings: 1 })).toEqual({ settings: 1 });
	});
	it("adds the daemon for a host", () => {
		expect(withDaemon(A)).toEqual({ daemon: A });
		expect(withDaemon(A, { settings: 1 })).toEqual({ settings: 1, daemon: A });
	});
});

describe("remoteSettingsView", () => {
	it("is loading before a result and for another daemon's result", () => {
		expect(remoteSettingsView(null, A)).toEqual({ status: "loading" });
		const s: RemoteSettingsState = { daemon: A, payload: payload(), error: null };
		expect(remoteSettingsView(s, B)).toEqual({ status: "loading" });
	});
	it("is ready with the payload for the same daemon", () => {
		const p = payload();
		expect(remoteSettingsView({ daemon: A, payload: p, error: null }, A)).toEqual({
			status: "ready",
			payload: p,
		});
	});
	it("surfaces a load error, never local values", () => {
		expect(remoteSettingsView({ daemon: A, payload: null, error: "refused" }, A)).toEqual({
			status: "error",
			message: "refused",
		});
	});
});

describe("applySaved", () => {
	const saved: RemoteSettingsState = { daemon: A, payload: payload(), error: null };
	const other: RemoteSettingsState = { daemon: B, payload: payload(), error: null };
	it("applies for the current target, whatever is held", () => {
		expect(applySaved(null, saved, A)).toBe(saved);
		expect(applySaved(other, saved, A)).toBe(saved);
	});
	it("updates the same daemon's state after the selection moved", () => {
		expect(applySaved({ ...saved, payload: null }, saved, B)).toBe(saved);
	});
	it("never replaces another daemon's state", () => {
		expect(applySaved(other, saved, B)).toBe(other);
		expect(applySaved(null, saved, null)).toBeNull();
	});
});

describe("default agents", () => {
	it("reads none when absent", () => {
		expect(defaultAgentsOf(null)).toEqual({});
		expect(defaultAgentsOf(payload())).toEqual({});
	});
	it("reads and replaces the map without touching the rest", () => {
		const p = payload({ claude: "coder" });
		expect(defaultAgentsOf(p)).toEqual({ claude: "coder" });
		const next = withDefaultAgents(p, { opencode: "plan" });
		expect(defaultAgentsOf(next)).toEqual({ opencode: "plan" });
		expect(next.settingsPath).toBe(p.settingsPath);
		expect(p.settings.defaultAgents).toEqual({ claude: "coder" });
	});
});

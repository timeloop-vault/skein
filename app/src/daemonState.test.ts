import { describe, expect, it } from "vitest";
import {
	bannerModel,
	createDaemonStateStore,
	type DaemonState,
	decideDaemon,
} from "./daemonState.ts";

const connected = (generation: number): DaemonState => ({
	state: "connected",
	instanceId: "i",
	build: "b",
	generation,
});

describe("decideDaemon", () => {
	it("is none before any state is known", () => {
		expect(decideDaemon(null, null)).toEqual({ kind: "none" });
	});
	it("boot connected, same generation: nothing", () => {
		expect(decideDaemon(connected(3), 3)).toEqual({ kind: "none" });
	});
	it("boot connected, higher generation: resync", () => {
		expect(decideDaemon(connected(4), 3)).toEqual({ kind: "resync" });
	});
	it("boot not connected, then connected: resync", () => {
		expect(decideDaemon(connected(1), null)).toEqual({ kind: "resync" });
	});
	it.each([
		{ state: "connecting" },
		{ state: "reconnecting" },
		{ state: "failed", message: "m" },
		{ state: "stopped", reason: "r" },
		{ state: "mismatch", kind: "build", daemon: "1", app: "2" },
	] as DaemonState[])("shows a banner for $state", (s) => {
		expect(decideDaemon(s, 3)).toEqual({ kind: "banner", state: s });
	});
});

describe("store", () => {
	it("remembers the first state's generation", () => {
		const st = createDaemonStateStore();
		st.event(connected(2));
		st.event({ state: "reconnecting" });
		st.event(connected(3));
		const { state, bootGeneration } = st.getSnapshot();
		expect(bootGeneration).toBe(2);
		expect(decideDaemon(state, bootGeneration)).toEqual({ kind: "resync" });
	});
	it("boot generation is null when the first state is not connected", () => {
		const st = createDaemonStateStore();
		st.event({ state: "connecting" });
		st.event(connected(1));
		expect(st.getSnapshot().bootGeneration).toBeNull();
	});
	it("drops a snapshot that arrives after an event", () => {
		const st = createDaemonStateStore();
		st.event(connected(2));
		st.snapshot({ state: "connecting" });
		expect(st.getSnapshot().state).toEqual(connected(2));
		expect(st.getSnapshot().bootGeneration).toBe(2);
	});
	it("applies a snapshot when no event came first, and notifies", () => {
		const st = createDaemonStateStore();
		let n = 0;
		st.subscribe(() => n++);
		st.snapshot(connected(5));
		expect(st.getSnapshot().bootGeneration).toBe(5);
		expect(n).toBe(1);
	});
});

describe("bannerModel", () => {
	const d = (s: DaemonState) => decideDaemon(s, 1);
	it("renders nothing when in step", () => {
		expect(bannerModel(d(connected(1)), false)).toBeNull();
		expect(bannerModel(d(connected(1)), true)).toBeNull();
	});
	it("connecting and reconnecting have no action", () => {
		expect(bannerModel(d({ state: "connecting" }), false)?.text).toBe(
			"Connecting to the Skein daemon…",
		);
		const r = bannerModel(d({ state: "reconnecting" }), false);
		expect(r?.text).toContain("Reconnecting");
		expect(r?.text).toContain("Terminals are frozen");
		expect(r?.actions).toEqual([]);
	});
	it("failed and stopped offer a start action", () => {
		const f = bannerModel(d({ state: "failed", message: "boom" }), false);
		expect(f?.text).toContain("boom");
		expect(f?.actions).toEqual([{ kind: "start", label: "Retry" }]);
		const s = bannerModel(d({ state: "stopped", reason: "quit" }), false);
		expect(s?.text).toContain("quit");
		expect(s?.actions).toEqual([{ kind: "start", label: "Start daemon" }]);
	});
	it("mismatch names the kind and both versions", () => {
		const m = bannerModel(d({ state: "mismatch", kind: "protocol", daemon: "4", app: "5" }), false);
		expect(m?.text).toContain("protocol");
		expect(m?.text).toContain("daemon 4");
		expect(m?.text).toContain("app 5");
		expect(m?.actions).toEqual([
			{ kind: "start", label: "Retry" },
			{ kind: "restartDaemon", label: "Restart daemon" },
		]);
	});
	it("stopped for the update offers Restart Skein and no Start daemon", () => {
		const s = bannerModel(d({ state: "stopped", reason: "update" }), false);
		expect(s?.text).toBe("The daemon is stopped for the update. Restart Skein to finish.");
		expect(s?.actions).toEqual([{ kind: "restartApp", label: "Restart Skein" }]);
	});
	it("resync with unsaved buffers offers Reload and says saving works", () => {
		const m = bannerModel({ kind: "resync" }, true);
		expect(m?.text).toContain("restarted");
		expect(m?.text).toContain("Saving still works");
		expect(m?.actions).toEqual([{ kind: "reload", label: "Reload" }]);
	});
	it("resync with clean buffers has no button (the page reloads itself)", () => {
		expect(bannerModel({ kind: "resync" }, false)?.actions).toEqual([]);
	});
});

describe("daemon state store: remote daemons (#986)", () => {
	it("ignores an event or snapshot with isLocal false", () => {
		const store = createDaemonStateStore();
		store.event({ state: "reconnecting", daemonId: "r", isLocal: false });
		expect(store.getSnapshot().state).toBeNull();
		store.snapshot({ state: "reconnecting", daemonId: "r", isLocal: false });
		expect(store.getSnapshot().state).toBeNull();
		store.event({ state: "connecting", daemonId: null, isLocal: true });
		expect(store.getSnapshot().state?.state).toBe("connecting");
	});
});

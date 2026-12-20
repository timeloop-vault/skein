import { describe, expect, it } from "vitest";
import type { DaemonId } from "../daemonKeys.ts";
import { buildHostOptions, type HostWorkspace, showHostPicker } from "./hostOptions.ts";

const id = (s: string) => s as DaemonId;
const L = id("local");
const A = id("a");
const B = id("b");

const ws = (entries: [DaemonId, HostWorkspace][]) => new Map(entries);

describe("buildHostOptions", () => {
	it("lists the local daemon first, never disabled", () => {
		const o = buildHostOptions({ local: L, hosts: [], workspaces: ws([]) });
		expect(o).toEqual([{ daemon: L, label: "This computer", isLocal: true, disabled: false }]);
	});

	it("has no local option while the local id is unknown", () => {
		expect(buildHostOptions({ local: null, hosts: [], workspaces: ws([]) })).toEqual([]);
	});

	it("keeps host-list order after local", () => {
		const o = buildHostOptions({
			local: L,
			hosts: [
				{ daemon: B, name: "Bee", live: true },
				{ daemon: A, name: "Ay", live: true },
			],
			workspaces: ws([
				[A, { kind: "root", root: "/a" }],
				[B, { kind: "root", root: "/b" }],
			]),
		});
		expect(o.map((x) => x.daemon)).toEqual([L, B, A]);
		expect(o[1]).toMatchObject({ label: "Bee", disabled: false, root: "/b", isLocal: false });
	});

	it("disables a host that is not live", () => {
		const o = buildHostOptions({
			local: L,
			hosts: [{ daemon: A, name: "Ay", live: false }],
			workspaces: ws([[A, { kind: "root", root: "/a" }]]),
		});
		expect(o[1]).toMatchObject({ disabled: true, reason: "not connected" });
		expect(o[1]?.root).toBeUndefined();
	});

	it("maps the workspace states", () => {
		const o = buildHostOptions({
			local: L,
			hosts: [
				{ daemon: A, name: "A", live: true },
				{ daemon: B, name: "B", live: true },
				{ daemon: id("c"), name: "C", live: true },
				{ daemon: id("d"), name: "D", live: true },
			],
			workspaces: ws([
				[A, { kind: "none" }],
				[B, { kind: "loading" }],
				[id("c"), { kind: "error", message: "boom" }],
			]),
		});
		expect(o[1]?.reason).toBe("no workspace root on this host");
		expect(o[2]?.reason).toBe("checking…");
		expect(o[3]).toMatchObject({ disabled: true, reason: "boom" });
		// No answer yet reads as loading.
		expect(o[4]).toMatchObject({ disabled: true, reason: "checking…" });
	});
});

describe("showHostPicker", () => {
	it("is false for local only, true with any remote option", () => {
		const local = buildHostOptions({ local: L, hosts: [], workspaces: ws([]) });
		expect(showHostPicker(local)).toBe(false);
		const both = buildHostOptions({
			local: L,
			hosts: [{ daemon: A, name: "A", live: false }],
			workspaces: ws([]),
		});
		expect(showHostPicker(both)).toBe(true);
	});
});

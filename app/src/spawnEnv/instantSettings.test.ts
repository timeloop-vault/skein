import { describe, expect, it } from "vitest";
import type { SpawnSettings, SpawnSettingsPayload } from "../types.ts";
import {
	buildInstantWrite,
	copyInstant,
	draftDiffers,
	INSTANT_KEYS,
	instantFingerprint,
} from "./instantSettings.ts";
import { withGroup } from "./toolGroups.ts";

const base = (over: Partial<SpawnSettings> = {}): SpawnSettings =>
	({
		schema: 1,
		shell: null,
		pathPrepend: [],
		extraEnv: [],
		injectClaudePlugin: true,
		injectOpencodeConfig: true,
		injectHermesConfig: true,
		stripHostEnv: true,
		...over,
	}) as unknown as SpawnSettings;

describe("instantSettings", () => {
	it("lists the injection switches, tool groups and sign-off settings", () => {
		expect([...INSTANT_KEYS]).toEqual([
			"injectClaudePlugin",
			"injectOpencodeConfig",
			"injectHermesConfig",
			"toolGroups",
			"signoffRequired",
			"projects",
		]);
	});

	it("copies only the instant fields", () => {
		const source = base({ injectClaudePlugin: false, shell: "/x" });
		const target = base({ shell: "/draft" });
		const out = copyInstant(source, withGroup(target, "mail", false));
		expect(out.injectClaudePlugin).toBe(false);
		expect(out.shell).toBe("/draft");
		expect(out.toolGroups).toBeUndefined();
		expect(target.injectClaudePlugin).toBe(true);
	});

	it("fingerprints instant changes only", () => {
		const a = base();
		expect(instantFingerprint(a)).toBe(instantFingerprint(base({ shell: "/z" })));
		expect(instantFingerprint(a)).not.toBe(instantFingerprint(base({ injectHermesConfig: false })));
		expect(instantFingerprint(a)).not.toBe(instantFingerprint(withGroup(a, "rooms", false)));
	});

	it("does not count instant fields as dirty", () => {
		const baseline = base();
		expect(draftDiffers(base({ injectClaudePlugin: false }), baseline)).toBe(false);
		expect(draftDiffers(withGroup(baseline, "mail", false), baseline)).toBe(false);
		expect(draftDiffers(base({ shell: "/typed" }), baseline)).toBe(true);
	});

	it("ignores key order and an instant key missing on one side", () => {
		const { toolGroups: _drop, ...rest } = base();
		const baseline = rest as SpawnSettings;
		expect(draftDiffers(base(), baseline)).toBe(false);
		expect(draftDiffers(baseline, base())).toBe(false);
		const reordered = Object.fromEntries(
			Object.entries(base()).reverse(),
		) as unknown as SpawnSettings;
		expect(draftDiffers(reordered, base())).toBe(false);
	});

	const payload = (degraded: string | null, settings = base()): SpawnSettingsPayload => ({
		settings,
		degraded,
		settingsPath: "p",
	});

	it("patches the freshly loaded settings, not a rendered copy", () => {
		const loaded = payload(null, base({ shell: "/on-disk" }));
		const out = buildInstantWrite(loaded, (c) => withGroup(c, "mail", false));
		expect(out.ok).toBe(true);
		if (out.ok) {
			expect(out.next.shell).toBe("/on-disk");
			expect(out.next.toolGroups?.mail).toBe(false);
		}
	});

	it("refuses to save over unreadable settings", () => {
		const out = buildInstantWrite(payload("bad json"), () => ({ injectClaudePlugin: false }));
		expect(out.ok).toBe(false);
		if (!out.ok) expect(out.error).toContain("bad json");
	});
});

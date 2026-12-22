import { describe, expect, it } from "vitest";
import { DEFAULT_CONTEXT_NUDGE } from "../contextNudge.ts";
import type { SpawnSettings } from "../types.ts";
import { withFreshSections } from "./envSave.ts";

const base = (over: Partial<SpawnSettings> = {}): SpawnSettings =>
	({
		schema: 1,
		shell: null,
		pathPrepend: [],
		extraEnv: [],
		envProfiles: [],
		injectClaudePlugin: true,
		injectOpencodeConfig: true,
		injectHermesConfig: true,
		...over,
	}) as unknown as SpawnSettings;

const loaded = (settings: SpawnSettings, degraded: string | null = null) => ({
	settings,
	degraded,
	settingsPath: "settings.json",
});

const saved = (fresh: SpawnSettings, draft: SpawnSettings): SpawnSettings => {
	const out = withFreshSections(loaded(fresh), draft);
	if (!out.ok) throw new Error(out.error);
	return out.next;
};

const stale = base({
	contextThreshold: 100,
	contextNudge: { enabled: true, body: "old" },
	contextLimits: [{ pattern: "old", limit: 1 }] as unknown as NonNullable<
		SpawnSettings["contextLimits"]
	>,
});

describe("withFreshSections", () => {
	it("takes the fresh context values over the draft's", () => {
		const fresh = base({
			contextThreshold: 200,
			contextNudge: { enabled: false, body: "new" },
			contextLimits: [],
		});
		const out = saved(fresh, stale);
		expect(out.contextThreshold).toBe(200);
		expect(out.contextNudge).toEqual({ enabled: false, body: "new" });
		expect(out.contextLimits).toEqual([]);
		expect(stale.contextThreshold).toBe(100);
	});

	it("keeps cleared values cleared", () => {
		for (const fresh of [base(), base({ contextThreshold: null, contextLimits: null })]) {
			const out = saved(fresh, stale);
			expect(out.contextThreshold).toBeNull();
			expect(out.contextNudge).toEqual(DEFAULT_CONTEXT_NUDGE);
			expect(out.contextLimits).toEqual([]);
		}
	});

	it("takes the instant switches from fresh and keeps the draft's own fields", () => {
		const draft = base({
			shell: "/draft",
			pathPrepend: ["/p"],
			extraEnv: [{ key: "A", value: "1" }],
			envProfiles: [{ name: "work", vars: [] }],
		});
		const out = saved(base({ injectClaudePlugin: false, shell: "/fresh" }), draft);
		expect(out.injectClaudePlugin).toBe(false);
		expect(out.shell).toBe("/draft");
		expect(out.pathPrepend).toEqual(["/p"]);
		expect(out.extraEnv).toEqual([{ key: "A", value: "1" }]);
		expect(out.envProfiles).toEqual([{ name: "work", vars: [] }]);
		expect(draft.injectClaudePlugin).toBe(true);
	});

	it("refuses when the file could not be read", () => {
		expect(withFreshSections(loaded(base(), "bad json"), stale)).toEqual({
			ok: false,
			error: "Not saved: settings.json could not be read (bad json).",
		});
	});
});

import { beforeEach, describe, expect, it, vi } from "vitest";
import { asDaemonId, parseRoomKey } from "./daemonKeys.ts";
import {
	DESIGN_PICKS_ITEM,
	DOCKED_DESIGN_ITEM,
	LAST_ACTIVE_ROOM_ITEM,
	LAYOUT_PREFIX,
	migratePrefKeys,
	migratePrefKeysAtBoot,
	RIGHT_PANE_TABS_ITEM,
} from "./prefsKeyMigration.ts";

class FakeStorage implements Storage {
	private readonly map = new Map<string, string>();
	get length(): number {
		return this.map.size;
	}
	clear(): void {
		this.map.clear();
	}
	getItem(key: string): string | null {
		return this.map.get(key) ?? null;
	}
	key(index: number): string | null {
		return [...this.map.keys()][index] ?? null;
	}
	removeItem(key: string): void {
		this.map.delete(key);
	}
	setItem(key: string, value: string): void {
		this.map.set(key, value);
	}
	snapshot(): Record<string, string> {
		return Object.fromEntries(this.map);
	}
}

const L = asDaemonId("local");
const O = asDaemonId("other");
const json = (s: Storage, k: string) => JSON.parse(s.getItem(k) ?? "null") as unknown;

let s: FakeStorage;
beforeEach(() => {
	s = new FakeStorage();
});

describe("migratePrefKeys", () => {
	it("rewrites lastActiveRoom", () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "r1");
		migratePrefKeys(s, L);
		expect(s.getItem(LAST_ACTIVE_ROOM_ITEM)).toBe("local/r1");
	});

	it("rewrites designPicks keys and values", () => {
		s.setItem(DESIGN_PICKS_ITEM, JSON.stringify({ r1: "h1", r2: "h2" }));
		migratePrefKeys(s, L);
		expect(json(s, DESIGN_PICKS_ITEM)).toEqual({ "local/r1": "local/h1", "local/r2": "local/h2" });
	});

	it("rewrites a bare value under an already keyed room", () => {
		s.setItem(DESIGN_PICKS_ITEM, JSON.stringify({ "local/r1": "h1" }));
		migratePrefKeys(s, L);
		expect(json(s, DESIGN_PICKS_ITEM)).toEqual({ "local/r1": "local/h1" });
	});

	it("rewrites rightPaneTabs", () => {
		s.setItem(RIGHT_PANE_TABS_ITEM, JSON.stringify({ r1: "review", r2: "design" }));
		migratePrefKeys(s, L);
		expect(json(s, RIGHT_PANE_TABS_ITEM)).toEqual({ "local/r1": "review", "local/r2": "design" });
	});

	it("rewrites dockedDesign", () => {
		s.setItem(DOCKED_DESIGN_ITEM, JSON.stringify({ h1: true }));
		migratePrefKeys(s, L);
		expect(json(s, DOCKED_DESIGN_ITEM)).toEqual({ "local/h1": true });
	});

	it("renames layout storage keys", () => {
		s.setItem(`${LAYOUT_PREFIX}r1`, "[1]");
		migratePrefKeys(s, L);
		expect(s.getItem(`${LAYOUT_PREFIX}r1`)).toBeNull();
		expect(s.getItem(`${LAYOUT_PREFIX}local/r1`)).toBe("[1]");
	});

	it("is idempotent", () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "r1");
		s.setItem(DESIGN_PICKS_ITEM, JSON.stringify({ r1: "h1" }));
		s.setItem(RIGHT_PANE_TABS_ITEM, JSON.stringify({ r1: "review" }));
		s.setItem(DOCKED_DESIGN_ITEM, JSON.stringify({ h1: true }));
		s.setItem(`${LAYOUT_PREFIX}r1`, "[1]");
		expect(migratePrefKeys(s, L)).toBeGreaterThan(0);
		const after = s.snapshot();
		expect(migratePrefKeys(s, L)).toBe(0);
		expect(s.snapshot()).toEqual(after);
	});

	it("leaves entries keyed for another daemon untouched", () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "other/r1");
		s.setItem(DESIGN_PICKS_ITEM, JSON.stringify({ "other/r1": "other/h1" }));
		s.setItem(DOCKED_DESIGN_ITEM, JSON.stringify({ "other/h1": true }));
		s.setItem(`${LAYOUT_PREFIX}other/r1`, "[2]");
		const before = s.snapshot();
		expect(migratePrefKeys(s, L)).toBe(0);
		expect(s.snapshot()).toEqual(before);
		expect(O).toBe("other");
	});

	it("keeps the keyed entry when a bare one collides", () => {
		s.setItem(
			DESIGN_PICKS_ITEM,
			JSON.stringify({ r1: "h-old", "local/r1": "local/h-new", r2: "h2" }),
		);
		s.setItem(RIGHT_PANE_TABS_ITEM, JSON.stringify({ r1: "context", "local/r1": "review" }));
		migratePrefKeys(s, L);
		expect(json(s, DESIGN_PICKS_ITEM)).toEqual({
			"local/r1": "local/h-new",
			"local/r2": "local/h2",
		});
		expect(json(s, RIGHT_PANE_TABS_ITEM)).toEqual({ "local/r1": "review" });
	});

	it("keeps the keyed layout when a bare one collides", () => {
		s.setItem(`${LAYOUT_PREFIX}r1`, "bare");
		s.setItem(`${LAYOUT_PREFIX}local/r1`, "keyed");
		migratePrefKeys(s, L);
		expect(s.getItem(`${LAYOUT_PREFIX}r1`)).toBeNull();
		expect(s.getItem(`${LAYOUT_PREFIX}local/r1`)).toBe("keyed");
	});

	it("leaves unparseable or wrong-shaped JSON untouched", () => {
		s.setItem(DESIGN_PICKS_ITEM, "{not json");
		s.setItem(RIGHT_PANE_TABS_ITEM, "[1,2]");
		s.setItem(DOCKED_DESIGN_ITEM, "null");
		const before = s.snapshot();
		expect(() => migratePrefKeys(s, L)).not.toThrow();
		expect(s.snapshot()).toEqual(before);
	});

	it("an unparseable lastActiveRoom reads as none through parseRoomKey", () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "/");
		migratePrefKeys(s, L);
		expect(parseRoomKey(s.getItem(LAST_ACTIVE_ROOM_ITEM) ?? "")).toBeNull();
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "r1");
		migratePrefKeys(s, L);
		expect(parseRoomKey(s.getItem(LAST_ACTIVE_ROOM_ITEM) ?? "")).toBe("local/r1");
	});

	it("does nothing on empty storage", () => {
		expect(migratePrefKeys(s, L)).toBe(0);
		expect(s.length).toBe(0);
	});
});

describe("migratePrefKeysAtBoot", () => {
	it("migrates with the resolved id", async () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "r1");
		await migratePrefKeysAtBoot({ storage: s, resolveId: async () => L });
		expect(s.getItem(LAST_ACTIVE_ROOM_ITEM)).toBe("local/r1");
	});

	it("skips when the id is null", async () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "r1");
		await migratePrefKeysAtBoot({ storage: s, resolveId: async () => null });
		expect(s.getItem(LAST_ACTIVE_ROOM_ITEM)).toBe("r1");
	});

	it("does not throw when the id lookup rejects", async () => {
		s.setItem(LAST_ACTIVE_ROOM_ITEM, "r1");
		const warn = vi.fn();
		await expect(
			migratePrefKeysAtBoot({
				storage: s,
				resolveId: () => Promise.reject(new Error("no daemon")),
				warn,
			}),
		).resolves.toBeUndefined();
		expect(warn).toHaveBeenCalledOnce();
		expect(s.getItem(LAST_ACTIVE_ROOM_ITEM)).toBe("r1");
	});
});

import { describe, expect, it, vi } from "vitest";
import { createLocalDaemonStore, isLocalDaemonEvent, isRemoteDaemon } from "./localDaemon.ts";

describe("isLocalDaemonEvent", () => {
	it("accepts only an event tagged with the known local id", () => {
		expect(isLocalDaemonEvent("d-1", "d-1")).toBe(true);
		expect(isLocalDaemonEvent("d-2", "d-1")).toBe(false);
	});
	it("drops an untagged event", () => {
		expect(isLocalDaemonEvent(undefined, "d-1")).toBe(false);
		expect(isLocalDaemonEvent(null, "d-1")).toBe(false);
	});
	it("drops everything while the local id is unknown", () => {
		expect(isLocalDaemonEvent("d-1", null)).toBe(false);
		expect(isLocalDaemonEvent(undefined, null)).toBe(false);
	});
});

describe("local daemon store", () => {
	it("is null until a state carries a non-null id", () => {
		const s = createLocalDaemonStore();
		expect(s.get()).toBeNull();
		s.note(null);
		s.note(undefined);
		expect(s.get()).toBeNull();
	});

	it("remembers the first id and keeps it", () => {
		const s = createLocalDaemonStore();
		s.note("d-1");
		s.note("d-2");
		s.note(null);
		expect(s.get()).toBe("d-1");
	});

	it("ignores a malformed id with one warning and does not throw", () => {
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		const s = createLocalDaemonStore();
		expect(() => s.note("")).not.toThrow();
		expect(() => s.note("")).not.toThrow();
		expect(s.get()).toBeNull();
		expect(warn).toHaveBeenCalledTimes(1);
		s.note("d-1");
		expect(s.get()).toBe("d-1");
		warn.mockRestore();
	});
});

describe("isRemoteDaemon", () => {
	it("is remote only when the local id is known and differs", () => {
		expect(isRemoteDaemon("d-2", "d-1")).toBe(true);
		expect(isRemoteDaemon("d-1", "d-1")).toBe(false);
	});
	it("is not provably remote while the local id is unknown", () => {
		expect(isRemoteDaemon("d-2", null)).toBe(false);
	});
});

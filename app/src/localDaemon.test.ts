import { describe, expect, it } from "vitest";
import { createLocalDaemonStore } from "./localDaemon.ts";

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
});

import { describe, expect, it } from "vitest";
import { createDocStore } from "./docStore.ts";

describe("createDocStore", () => {
	it("bumps the version and calls subscribers on notify", () => {
		let text = "a";
		const store = createDocStore(() => text);
		let calls = 0;
		const off = store.subscribe(() => calls++);
		expect(store.getVersion()).toBe(0);
		text = "b";
		store.notify();
		expect(store.getVersion()).toBe(1);
		expect(store.getText()).toBe("b");
		expect(calls).toBe(1);
		off();
		store.notify();
		expect(calls).toBe(1);
	});

	it("tolerates a listener removed during notify", () => {
		const store = createDocStore(() => "");
		const calls: string[] = [];
		const offB = store.subscribe(() => calls.push("b"));
		store.subscribe(() => {
			calls.push("a");
			offB();
		});
		store.notify();
		store.notify();
		expect(calls.filter((c) => c === "a")).toHaveLength(2);
		expect(calls.filter((c) => c === "b").length).toBeLessThanOrEqual(1);
	});

	it("getText reflects the latest value", () => {
		let text = "x";
		const store = createDocStore(() => text);
		expect(store.getText()).toBe("x");
		text = "y";
		expect(store.getText()).toBe("y");
	});
});

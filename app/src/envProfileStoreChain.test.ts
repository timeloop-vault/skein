import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

import { queueSettingsWrite } from "./envProfileStore.ts";

describe("queueSettingsWrite", () => {
	it("a hung write of one daemon does not hold another's", async () => {
		const hung = queueSettingsWrite(() => new Promise<void>(() => {}), "remote-1");
		void hung;
		await expect(queueSettingsWrite(async () => "local")).resolves.toBe("local");
		await expect(queueSettingsWrite(async () => "other", "remote-2")).resolves.toBe("other");
	});

	it("writes of one daemon run in order, even after a failure", async () => {
		const order: number[] = [];
		const a = queueSettingsWrite(async () => {
			await Promise.resolve();
			order.push(1);
			throw new Error("x");
		}, "d");
		const b = queueSettingsWrite(async () => {
			order.push(2);
		}, "d");
		await expect(a).rejects.toThrow("x");
		await b;
		expect(order).toEqual([1, 2]);
	});
});

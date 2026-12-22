import { describe, expect, it } from "vitest";
import { createPendingValue } from "./pendingValue.ts";

const deferred = () => {
	let resolve!: () => void;
	let reject!: (e: Error) => void;
	const promise = new Promise<void>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
};

describe("createPendingValue", () => {
	it("answers with the saved value when nothing is in flight", () => {
		expect(createPendingValue<string>().latest("a")).toBe("a");
	});

	it("answers with the last request until every write settled", async () => {
		const pending = createPendingValue<string>();
		const b = deferred();
		const a = deferred();
		const first = pending.track("b", () => b.promise);
		const second = pending.track("a", () => a.promise);
		expect(pending.latest("a")).toBe("a");
		b.resolve();
		await first;
		expect(pending.latest("b")).toBe("a");
		a.resolve();
		await second;
		expect(pending.latest("saved")).toBe("saved");
	});

	it("forgets a failed request, so a retry is a change again", async () => {
		const pending = createPendingValue<string>();
		const b = deferred();
		const write = pending.track("b", () => b.promise);
		expect(pending.latest("a")).toBe("b");
		b.reject(new Error("no"));
		await expect(write).rejects.toThrow("no");
		expect(pending.latest("a")).toBe("a");
	});
});

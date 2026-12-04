import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { ImageUrlCache } from "./mdImages.ts";

let n = 0;
let create: ReturnType<typeof vi.spyOn>;
let revoke: ReturnType<typeof vi.spyOn>;

beforeEach(() => {
	invokeMock.mockReset();
	n = 0;
	create = vi.spyOn(URL, "createObjectURL").mockImplementation(() => `blob:t/${++n}`);
	revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

describe("ImageUrlCache", () => {
	it("shares one request between duplicate gets", async () => {
		invokeMock.mockResolvedValue(new ArrayBuffer(1));
		const c = new ImageUrlCache();
		const [a, b] = await Promise.all([c.get("/r/a.png"), c.get("/r/a.png")]);
		expect(a).toBe(b);
		expect(invokeMock).toHaveBeenCalledTimes(1);
		expect(create).toHaveBeenCalledTimes(1);
	});

	it("revokes every minted URL on dispose", async () => {
		invokeMock.mockResolvedValue(new ArrayBuffer(1));
		const c = new ImageUrlCache();
		const url = await c.get("/r/a.png");
		c.dispose();
		expect(revoke).toHaveBeenCalledWith(url);
	});

	it("revokes a URL whose bytes arrive after dispose", async () => {
		let resolve: (b: ArrayBuffer) => void = () => {};
		invokeMock.mockReturnValue(new Promise<ArrayBuffer>((r) => (resolve = r)));
		const c = new ImageUrlCache();
		const p = c.get("/r/a.png");
		c.dispose();
		resolve(new ArrayBuffer(1));
		const url = await p;
		expect(revoke).toHaveBeenCalledWith(url);
	});

	it("evict revokes the URL and makes the next get re-read the file", async () => {
		invokeMock.mockResolvedValue(new ArrayBuffer(1));
		const c = new ImageUrlCache();
		const first = await c.get("/r/a.png");
		c.evict("/r/a.png");
		await Promise.resolve();
		expect(revoke).toHaveBeenCalledWith(first);
		const second = await c.get("/r/a.png");
		expect(second).not.toBe(first);
		expect(invokeMock).toHaveBeenCalledTimes(2);
	});

	it("retries a failed load", async () => {
		invokeMock.mockRejectedValueOnce(new Error("boom")).mockResolvedValueOnce(new ArrayBuffer(1));
		const c = new ImageUrlCache();
		await expect(c.get("/r/a.png")).rejects.toThrow("boom");
		await Promise.resolve();
		await expect(c.get("/r/a.png")).resolves.toMatch(/^blob:/);
		expect(invokeMock).toHaveBeenCalledTimes(2);
	});
});

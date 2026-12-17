import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import { asDaemonId, roomKey } from "../daemonKeys.ts";
import { TEST_DAEMON } from "../testDaemon.ts";

type Mod = typeof import("./store.ts");

const DB = asDaemonId("d-other");
const key = (id: string, daemon = TEST_DAEMON) => roomKey(daemon, id);

function row(roomId: string, body: string) {
	return { roomId, body, createdMs: 1 };
}

function deferred<T>() {
	let resolve!: (v: T) => void;
	let reject!: (e: unknown) => void;
	const promise = new Promise<T>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
}

async function load(): Promise<Mod["reportedStatus"]> {
	vi.resetModules();
	const mod: Mod = await import("./store.ts");
	mod.reportedStatus.setDaemons([TEST_DAEMON]);
	return mod.reportedStatus;
}

describe("reportedStatus.refresh", () => {
	beforeEach(() => {
		invokeMock.mockReset();
	});

	it("ends with the newer rows when refreshes overlap", async () => {
		const first = deferred<unknown[]>();
		const second = deferred<unknown[]>();
		invokeMock.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
		const store = await load();
		store.getAll(); // starts the first fetch
		const p = store.refresh();
		first.resolve([row("a", "old")]);
		await vi.waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(2));
		second.resolve([row("a", "new")]);
		await p;
		expect(store.get(key("a"))?.body).toBe("new");
	});

	it("runs exactly one more fetch for several refreshes during one in flight", async () => {
		const first = deferred<unknown[]>();
		invokeMock.mockReturnValueOnce(first.promise).mockResolvedValue([row("a", "x")]);
		const store = await load();
		store.getAll();
		const p1 = store.refresh();
		const p2 = store.refresh();
		first.resolve([]);
		await Promise.all([p1, p2]);
		expect(invokeMock).toHaveBeenCalledTimes(2);
		expect(store.get(key("a"))?.body).toBe("x");
	});

	it("keeps the previous rows when a fetch fails", async () => {
		invokeMock.mockResolvedValue([row("a", "kept")]);
		const store = await load();
		store.getAll();
		await store.refresh();
		expect(store.get(key("a"))?.body).toBe("kept");
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		invokeMock.mockRejectedValueOnce(new Error("boom"));
		await store.refresh();
		expect(store.get(key("a"))?.body).toBe("kept");
		expect(warn).toHaveBeenCalled();
		warn.mockRestore();
	});

	it("holds one room id on two daemons apart and asks each daemon once (#986)", async () => {
		invokeMock.mockImplementation((_cmd: string, args: { daemon: string }) =>
			Promise.resolve([row("a", args.daemon === "d-other" ? "from B" : "from A")]),
		);
		const store = await load();
		store.setDaemons([TEST_DAEMON, DB]);
		store.getAll();
		await store.refresh();
		expect(store.get(key("a"))?.body).toBe("from A");
		expect(store.get(key("a", DB))?.body).toBe("from B");
		const perDaemon = invokeMock.mock.calls
			.map((c) => (c[1] as { daemon: string }).daemon)
			.filter((d, i, all) => all.indexOf(d) === i);
		expect(perDaemon.sort()).toEqual(["d-other", "d-test"]);
	});

	it("a failing daemon keeps its own rows and does not disturb the other (#986)", async () => {
		invokeMock.mockImplementation((_cmd: string, args: { daemon: string }) =>
			Promise.resolve([row("a", args.daemon === "d-other" ? "B1" : "A1")]),
		);
		const store = await load();
		store.setDaemons([TEST_DAEMON, DB]);
		store.getAll();
		await store.refresh();
		const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
		invokeMock.mockImplementation((_cmd: string, args: { daemon: string }) =>
			args.daemon === "d-other"
				? Promise.reject(new Error("down"))
				: Promise.resolve([row("a", "A2")]),
		);
		await store.refresh();
		expect(store.get(key("a"))?.body).toBe("A2");
		expect(store.get(key("a", DB))?.body).toBe("B1");
		warn.mockRestore();
	});
});

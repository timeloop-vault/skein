import { beforeEach, describe, expect, it, vi } from "vitest";
import { roomKey } from "./daemonKeys.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import { openInRoomDesign, setOpenInDesignHandler } from "./designOpen.ts";

describe("openInRoomDesign", () => {
	const open = vi.fn();
	const rootOf = vi.fn();
	beforeEach(() => {
		invoke.mockReset();
		open.mockReset();
		rootOf.mockReset();
		setOpenInDesignHandler(null);
	});

	it("declines with no handler", async () => {
		expect(await openInRoomDesign(roomKey(TEST_DAEMON, "r1"), "/r/a.html")).toBe(false);
		expect(invoke).not.toHaveBeenCalled();
	});
	it("declines when the room has no root", async () => {
		rootOf.mockReturnValue(undefined);
		setOpenInDesignHandler({ rootOf, open });
		expect(await openInRoomDesign(roomKey(TEST_DAEMON, "r1"), "/r/a.html")).toBe(false);
		expect(invoke).not.toHaveBeenCalled();
	});
	it("declines when the path is not a file inside the room", async () => {
		rootOf.mockReturnValue("/r");
		invoke.mockResolvedValue(null);
		setOpenInDesignHandler({ rootOf, open });
		expect(await openInRoomDesign(roomKey(TEST_DAEMON, "r1"), "/elsewhere/a.html")).toBe(false);
		expect(invoke).toHaveBeenCalledWith("files_path_in_room", {
			daemon: TEST_DAEMON,
			root: "/r",
			path: "/elsewhere/a.html",
		});
		expect(open).not.toHaveBeenCalled();
	});
	it("hands the room-relative path to the handler", async () => {
		rootOf.mockReturnValue("/r");
		invoke.mockResolvedValue("site/index.html");
		open.mockResolvedValue(true);
		setOpenInDesignHandler({ rootOf, open });
		expect(await openInRoomDesign(roomKey(TEST_DAEMON, "r1"), "/r/site/index.html")).toBe(true);
		expect(open).toHaveBeenCalledWith(roomKey(TEST_DAEMON, "r1"), "site/index.html");
	});
	it("propagates the handler declining", async () => {
		rootOf.mockReturnValue("/r");
		invoke.mockResolvedValue("a.html");
		open.mockResolvedValue(false);
		setOpenInDesignHandler({ rootOf, open });
		expect(await openInRoomDesign(roomKey(TEST_DAEMON, "r1"), "/r/a.html")).toBe(false);
	});
});

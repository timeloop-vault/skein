import { beforeEach, describe, expect, it, vi } from "vitest";
import { roomKey } from "./daemonKeys.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import {
	joinRootRel,
	leafOfRel,
	openInRoomFiles,
	parentOfRel,
	pickFilesHarness,
	registerFilesPane,
	requestFilesOpen,
	resetFilesControl,
	setOpenInFilesHandler,
} from "./filesControl.ts";
import { hk } from "./phaseTestSupport.ts";
import type { Harness } from "./types.ts";

const h = (id: string, kind: string): Harness => ({ id, kind }) as unknown as Harness;

describe("pickFilesHarness", () => {
	it("prefers the active files harness", () => {
		const room = {
			harnesses: [h("a", "files"), h("b", "files"), h("c", "claude")],
			activeHarnessId: "b",
		};
		expect(pickFilesHarness(room)?.id).toBe("b");
	});
	it("falls back to the first files harness", () => {
		const room = {
			harnesses: [h("c", "claude"), h("a", "files"), h("b", "files")],
			activeHarnessId: "c",
		};
		expect(pickFilesHarness(room)?.id).toBe("a");
	});
	it("ignores other non-PTY kinds and returns null when none", () => {
		const room = { harnesses: [h("d", "design"), h("c", "claude")], activeHarnessId: "d" };
		expect(pickFilesHarness(room)).toBeNull();
	});
});

describe("path helpers", () => {
	it("joins with the root's separator", () => {
		expect(joinRootRel("C:\\r\\wt", "src/a/b.ts")).toBe("C:\\r\\wt\\src\\a\\b.ts");
		expect(joinRootRel("/home/u/wt/", "src/a.ts")).toBe("/home/u/wt/src/a.ts");
		expect(joinRootRel("C:/r", "x.ts")).toBe("C:/r/x.ts");
		expect(joinRootRel("/r", "")).toBe("/r");
	});
	it("splits parent and leaf", () => {
		expect(parentOfRel("src/a/b.ts")).toBe("src/a");
		expect(parentOfRel("b.ts")).toBe("");
		expect(leafOfRel("src/a/b.ts")).toBe("b.ts");
		expect(leafOfRel("b.ts")).toBe("b.ts");
	});
});

describe("openInRoomFiles", () => {
	it("asks the room's daemon whether the path is inside the room", async () => {
		invoke.mockReset();
		invoke.mockResolvedValue("src/a.ts");
		const open = vi.fn().mockResolvedValue(true);
		setOpenInFilesHandler({ rootOf: () => "/r", open });
		const key = roomKey(TEST_DAEMON, "r1");
		expect(await openInRoomFiles(key, "/r/src/a.ts")).toBe(true);
		expect(invoke).toHaveBeenCalledWith("files_path_in_room", {
			daemon: TEST_DAEMON,
			root: "/r",
			path: "/r/src/a.ts",
		});
		expect(open).toHaveBeenCalledWith(key, "src/a.ts");
		setOpenInFilesHandler(null);
	});
});

describe("pending opens", () => {
	beforeEach(resetFilesControl);

	it("opens straight away on a registered pane", () => {
		const openPath = vi.fn();
		registerFilesPane(hk("h1"), { openPath });
		requestFilesOpen(hk("h1"), "a.ts");
		expect(openPath).toHaveBeenCalledWith("a.ts");
	});
	it("parks an open for an unmounted pane and consumes it once, latest wins", () => {
		requestFilesOpen(hk("h1"), "a.ts");
		requestFilesOpen(hk("h1"), "b.ts");
		const openPath = vi.fn();
		const dispose = registerFilesPane(hk("h1"), { openPath });
		expect(openPath).toHaveBeenCalledTimes(1);
		expect(openPath).toHaveBeenCalledWith("b.ts");
		dispose();
		const again = vi.fn();
		registerFilesPane(hk("h1"), { openPath: again });
		expect(again).not.toHaveBeenCalled();
	});
	it("a disposed pane parks the next open", () => {
		const first = vi.fn();
		registerFilesPane(hk("h1"), { openPath: first })();
		requestFilesOpen(hk("h1"), "c.ts");
		expect(first).not.toHaveBeenCalled();
		const second = vi.fn();
		registerFilesPane(hk("h1"), { openPath: second });
		expect(second).toHaveBeenCalledWith("c.ts");
	});
	it("keeps pending opens per harness", () => {
		requestFilesOpen(hk("h1"), "a.ts");
		const other = vi.fn();
		registerFilesPane(hk("h2"), { openPath: other });
		expect(other).not.toHaveBeenCalled();
	});
});

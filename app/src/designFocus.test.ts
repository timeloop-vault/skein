import { describe, expect, it, vi } from "vitest";
import { asDaemonId, roomKey } from "./daemonKeys.ts";
import {
	pickDesignHarness,
	publishDesignFocus,
	subscribeDesignFocus,
	takeDesignFocus,
} from "./designFocus.ts";
import { hk } from "./phaseTestSupport.ts";
import { TEST_DAEMON } from "./testDaemon.ts";

const f = (harnessId: string, threadId = "t") => ({
	roomId: roomKey(TEST_DAEMON, "r"),
	harnessId: hk(harnessId),
	entry: "a.html",
	threadId,
});

describe("design focus", () => {
	it("stays pending when nobody is subscribed", () => {
		publishDesignFocus(f("h1"));
		expect(takeDesignFocus(hk("h1"))?.threadId).toBe("t");
		expect(takeDesignFocus(hk("h1"))).toBeUndefined();
	});

	it("is not left pending once a subscriber heard it", () => {
		const heard: string[] = [];
		const off = subscribeDesignFocus(hk("h2"), (x) => heard.push(x.threadId));
		publishDesignFocus(f("h2"));
		off();
		expect(heard).toEqual(["t"]);
		expect(takeDesignFocus(hk("h2"))).toBeUndefined();
	});

	it("notifies subscribers and stops after unsubscribe", () => {
		const cb = vi.fn();
		const off = subscribeDesignFocus(hk("h3"), cb);
		publishDesignFocus(f("h3"));
		expect(cb).toHaveBeenCalledTimes(1);
		off();
		publishDesignFocus(f("h3", "t2"));
		expect(cb).toHaveBeenCalledTimes(1);
		expect(takeDesignFocus(hk("h3"))?.threadId).toBe("t2");
	});

	it("keeps only the latest pending request per harness", () => {
		publishDesignFocus(f("h4", "old"));
		publishDesignFocus(f("h4", "new"));
		publishDesignFocus(f("h5"));
		expect(takeDesignFocus(hk("h4"))?.threadId).toBe("new");
		expect(takeDesignFocus(hk("h4"))).toBeUndefined();
		expect(takeDesignFocus(hk("h5"))?.threadId).toBe("t");
	});
});

describe("pickDesignHarness", () => {
	const h = (id: string, kind: "design" | "claude", designEntry?: string) => ({
		key: hk(id),
		kind,
		...(designEntry ? { designEntry } : {}),
	});
	it("prefers the harness already on the entry", () => {
		const room = { harnesses: [h("a", "design", "x.html"), h("b", "design", "a.html")] };
		expect(pickDesignHarness(room, "a.html")).toEqual({ harnessId: hk("b"), setEntry: false });
	});
	it("falls back to the first design harness", () => {
		const room = { harnesses: [h("c", "claude"), h("a", "design", "x.html"), h("b", "design")] };
		expect(pickDesignHarness(room, "a.html")).toEqual({ harnessId: hk("a"), setEntry: true });
	});
	it("is null without a design harness", () => {
		expect(pickDesignHarness({ harnesses: [h("c", "claude")] }, "a.html")).toBeNull();
	});
});

describe("two daemons with the same harness id (#986)", () => {
	const other = asDaemonId("d-other");

	it("keeps a pending request per daemon", () => {
		publishDesignFocus(f("h1", "on-a"));
		publishDesignFocus({ ...f("h1", "on-b"), harnessId: hk("h1", other) });
		expect(takeDesignFocus(hk("h1", other))?.threadId).toBe("on-b");
		expect(takeDesignFocus(hk("h1"))?.threadId).toBe("on-a");
	});

	it("a subscriber hears only its own daemon's request", () => {
		const cb = vi.fn();
		const off = subscribeDesignFocus(hk("h6"), cb);
		publishDesignFocus({ ...f("h6"), harnessId: hk("h6", other) });
		off();
		expect(cb).not.toHaveBeenCalled();
		expect(takeDesignFocus(hk("h6", other))?.threadId).toBe("t");
	});
});

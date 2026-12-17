import { describe, expect, it, vi } from "vitest";
import { splitHarnessKey } from "./daemonKeys.ts";
import { mailHold } from "./mailHold.ts";
import { hk } from "./phaseTestSupport.ts";

describe("mailHold store", () => {
	it("sets, clears and notifies once per change", () => {
		const cb = vi.fn();
		const un = mailHold.subscribe(hk("h1"), cb);
		mailHold.set(hk("h1"), true);
		mailHold.set(hk("h1"), true);
		expect(mailHold.get(hk("h1")).held).toBe(true);
		mailHold.setReleaseRefusal(hk("h1"), "nope");
		expect(mailHold.get(hk("h1"))).toEqual({ held: true, releaseRefusal: "nope" });
		mailHold.set(hk("h1"), false);
		expect(mailHold.get(hk("h1"))).toEqual({ held: false });
		expect(cb).toHaveBeenCalledTimes(3);
		un();
	});

	it("keeps a held entry when a deliver-now refusal is recorded (no set(false) on that path)", () => {
		mailHold.set(hk("h3"), true);
		mailHold.setReleaseRefusal(hk("h3"), "not ready");
		expect(mailHold.get(hk("h3"))).toEqual({ held: true, releaseRefusal: "not ready" });
	});

	it("forget drops the entry", () => {
		mailHold.set(hk("h2"), true);
		mailHold.forget(hk("h2"));
		expect(mailHold.get(hk("h2")).held).toBe(false);
	});

	it("subscribeHeld fires only when the held flag turns true or false", () => {
		const seen: string[] = [];
		const un = mailHold.subscribeHeld((id, held) =>
			seen.push(`${splitHarnessKey(id).harnessId}:${held}`),
		);
		mailHold.set(hk("s1"), true);
		mailHold.set(hk("s1"), true);
		mailHold.setReleaseRefusal(hk("s1"), "no");
		mailHold.set(hk("s1"), false);
		mailHold.set(hk("s1"), false);
		mailHold.set(hk("s2"), true);
		mailHold.forget(hk("s2"));
		mailHold.setReleaseRefusal(hk("s3"), "no");
		mailHold.forget(hk("s3"));
		un();
		mailHold.set(hk("s4"), true);
		expect(seen).toEqual(["s1:true", "s1:false", "s2:true", "s2:false"]);
	});
});

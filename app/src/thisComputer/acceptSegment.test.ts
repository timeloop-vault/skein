import { describe, expect, it } from "vitest";
import { acceptSegment } from "./acceptSegment.ts";
import { status } from "./testStatus.ts";

describe("acceptSegment", () => {
	it("shows nothing while unknown or off", () => {
		expect(acceptSegment(null)).toBeNull();
		expect(acceptSegment(status({ state: "off" }))).toBeNull();
	});
	it("counts the connected devices", () => {
		const text = (connectedDevices: number) => acceptSegment(status({ connectedDevices }))?.text;
		expect([text(0), text(1), text(3)]).toEqual([
			"Accepting",
			"Accepting · 1 device",
			"Accepting · 3 devices",
		]);
		expect(acceptSegment(status())?.title).toContain("192.168.1.5:7443");
	});
	it("shows the error while retrying", () => {
		expect(acceptSegment(status({ state: "retrying", error: "address in use" }))).toEqual({
			text: "Accepting: waiting",
			title: "address in use",
		});
	});
});

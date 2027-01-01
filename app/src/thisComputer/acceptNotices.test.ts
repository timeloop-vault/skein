import { describe, expect, it } from "vitest";
import { DEVICE_NAME_MAX, devicePairedNotice, turnedOnNotice } from "./acceptNotices.ts";
import { status } from "./testStatus.ts";

const off = status({ state: "off" });

describe("turnedOnNotice", () => {
	it("tells when accepting leaves off", () => {
		expect(turnedOnNotice(off, status())).toEqual({
			title: "Skein accepts connections",
			body: "Other computers can connect to this one on 192.168.1.5:7443.",
		});
		expect(turnedOnNotice(off, status({ state: "retrying" }))).not.toBeNull();
		expect(turnedOnNotice(off, status({ address: "fd00::1" }))?.body).toContain("[fd00::1]:7443");
	});
	it("is silent otherwise", () => {
		expect(turnedOnNotice(null, status())).toBeNull();
		expect(turnedOnNotice(status(), status({ state: "retrying" }))).toBeNull();
		expect(turnedOnNotice(status({ state: "retrying" }), status())).toBeNull();
		expect(turnedOnNotice(status(), off)).toBeNull();
		expect(turnedOnNotice(off, off)).toBeNull();
	});
});

describe("devicePairedNotice", () => {
	it("names the device", () => {
		expect(devicePairedNotice("Laptop")).toEqual({
			title: "New device paired",
			body: "Laptop can now log in to this computer as you.",
		});
	});
	it("drops Unicode noncharacters", () => {
		const raw = "a\uFDD0b\uFDEFc\uFFFEd\uFFFF\u{1FFFE}\u{10FFFF}";
		expect(devicePairedNotice(raw).body).toMatch(/^abcd can now/);
	});
	it("strips control characters and caps the name", () => {
		expect(devicePairedNotice("a\nb\u0007\u202Ec").body).toMatch(/^abc can now/);
		const long = devicePairedNotice("x".repeat(200)).body;
		expect(long.startsWith(`${"x".repeat(DEVICE_NAME_MAX)} can now`)).toBe(true);
		expect(devicePairedNotice(" \t ").body).toMatch(/^An unnamed device/);
	});
});

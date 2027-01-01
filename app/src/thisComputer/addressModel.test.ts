import { describe, expect, it } from "vitest";
import {
	addressNote,
	addressOptions,
	chooseDraft,
	classifyAddress,
	liveDraft,
	parsePort,
	selectedAddress,
} from "./addressModel.ts";

const addr = (address: string, iface = "eth0") => ({ address, interface: iface });

describe("classifyAddress", () => {
	it("knows overlays by range and by interface name", () => {
		expect(classifyAddress("fd7a:115c:a1e0::1", "eth0")).toBe("overlay");
		for (const a of ["100.64.0.1", "100.127.255.254"]) {
			expect(classifyAddress(a, "tailscale0")).toBe("overlay");
			expect(classifyAddress(a, "Tailscale")).toBe("overlay");
		}
		for (const i of ["tailscale0", "wg0", "ztabc", "utun3", "tun0", "WireGuard", "ZeroTier One"]) {
			expect(classifyAddress("10.0.0.1", i)).toBe("overlay");
		}
	});

	it("does not take carrier NAT or a public tunnel address for an overlay", () => {
		for (const i of ["eth0", "wwan0"]) {
			expect(classifyAddress("100.64.0.1", i)).toBe("public");
		}
		expect(classifyAddress("8.8.8.8", "tun0")).toBe("public");
		expect(classifyAddress("2001:db8::1", "wg0")).toBe("public");
		expect(classifyAddress("fd00::1", "wg0")).toBe("overlay");
		const note = addressNote(addressOptions([addr("100.64.0.1", "wwan0")], undefined)[0]);
		expect(note).toContain("carrier-grade NAT");
	});

	it("gives loopback its own note, listed or not", () => {
		for (const a of ["127.0.0.1", "127.9.9.9", "::1"]) {
			expect(classifyAddress(a, "lo")).toBe("loopback");
			for (const found of [null, [], [addr(a, "lo")]]) {
				const option = addressOptions(found, a).find((o) => o.value === a);
				expect(option?.label).not.toContain("not available");
				expect(addressNote(option)).toContain("Only this computer");
			}
		}
	});

	it("tells local networks from public addresses", () => {
		for (const a of ["10.1.2.3", "172.16.0.1", "172.31.0.1", "192.168.1.1", "fd00::1", "fc00::1"]) {
			expect(classifyAddress(a, "eth0")).toBe("lan");
		}
		for (const a of ["100.63.0.1", "100.128.0.1", "172.32.0.1", "8.8.8.8", "2001:db8::1"]) {
			expect(classifyAddress(a, "eth0")).toBe("public");
		}
	});
});

describe("addressOptions", () => {
	const found = [addr("8.8.8.8"), addr("192.168.1.2"), addr("100.64.0.5", "tailscale0")];

	it("puts overlays first and all addresses last", () => {
		const options = addressOptions(found, undefined);
		expect(options.map((o) => o.kind)).toEqual(["overlay", "lan", "public", "all"]);
		expect(options[0]?.label).toBe("100.64.0.5 (tailscale0), recommended");
	});

	it("keeps a stored address that is gone", () => {
		const gone = addressOptions(found, "10.9.9.9").find((o) => o.value === "10.9.9.9");
		expect(gone).toMatchObject({ kind: "missing", label: "10.9.9.9 (not available now)" });
		expect(addressOptions(null, "10.9.9.9")[0]?.label).toBe("10.9.9.9");
		expect(addressOptions(found, "0.0.0.0")).toHaveLength(4);
	});

	it("preselects only an overlay address", () => {
		expect(selectedAddress(addressOptions(found, undefined), undefined)).toBe("100.64.0.5");
		expect(selectedAddress(addressOptions([addr("192.168.1.2")], undefined), undefined)).toBe("");
		expect(selectedAddress(addressOptions(found, "192.168.1.2"), "192.168.1.2")).toBe(
			"192.168.1.2",
		);
	});

	it("has a note for every kind", () => {
		expect(addressNote({ value: "a", label: "a", kind: "overlay" })).toContain("private network");
		for (const k of ["lan", "public", "loopback", "all", "missing"] as const) {
			expect(addressNote({ value: "10.0.0.1", label: "a", kind: k })).not.toBeNull();
		}
	});
});

describe("address draft", () => {
	const on = { enabled: true, address: "10.0.0.1" };
	const options = addressOptions([addr("10.0.0.1"), addr("10.0.0.2")], "10.0.0.1");

	it("saves at once only while off", () => {
		expect(chooseDraft({ enabled: false }, "10.0.0.2")).toEqual({ draft: null, save: true });
		expect(chooseDraft(on, "10.0.0.2")).toEqual({
			draft: { value: "10.0.0.2", base: "10.0.0.1" },
			save: false,
		});
		expect(chooseDraft(on, "10.0.0.1")).toEqual({ draft: null, save: false });
	});

	it("drops the draft when the stored setting changes", () => {
		const draft = { value: "10.0.0.2", base: "10.0.0.1" };
		expect(liveDraft(draft, on, options)).toBe("10.0.0.2");
		expect(liveDraft(draft, { enabled: true, address: "0.0.0.0" }, options)).toBeNull();
		expect(liveDraft(draft, { ...on, enabled: false }, options)).toBeNull();
		expect(liveDraft(draft, on, [])).toBeNull();
	});
});

describe("parsePort", () => {
	it("takes 1 to 65535 only", () => {
		expect(parsePort(" 7443 ")).toBe(7443);
		expect(parsePort("1")).toBe(1);
		expect(parsePort("65535")).toBe(65535);
		for (const bad of ["", "0", "65536", "-1", "1.5", "0x10", "1e3"]) {
			expect(parsePort(bad)).toBeNull();
		}
	});
});

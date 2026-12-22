import { describe, expect, it } from "vitest";
import {
	commitDecision,
	describeEffective,
	formatFailure,
	settleSave,
	type UpdaterDiagnosisDto,
} from "./updaterProxy.ts";

const URL_A = "http://127.0.0.1:3128/";

describe("commitDecision", () => {
	it("stores a new value, trimmed", () => {
		expect(commitDecision(`  ${URL_A} `, null)).toEqual({ kind: "store", value: URL_A });
		expect(commitDecision("http://p:1/", URL_A)).toEqual({ kind: "store", value: "http://p:1/" });
	});
	it("clears when emptied with something stored", () => {
		expect(commitDecision("  ", URL_A)).toEqual({ kind: "clear" });
	});
	it("leaves the stored (redacted) value alone", () => {
		expect(commitDecision(` ${URL_A} `, URL_A)).toEqual({ kind: "unchanged" });
		expect(commitDecision(" ", null)).toEqual({ kind: "unchanged" });
	});
});

describe("settleSave", () => {
	it("shows the stored form after a store", () => {
		expect(settleSave("p:1", "p:1", URL_A, { ok: true, setting: "http://p:1/" })).toEqual({
			text: "http://p:1/",
			error: undefined,
		});
	});
	it("empties after a clear", () => {
		expect(settleSave(" ", " ", URL_A, { ok: true, setting: null })).toEqual({
			text: "",
			error: undefined,
		});
	});
	it("keeps the text and shows the reason on rejection", () => {
		expect(settleSave("socks5://p:1", "socks5://p:1", URL_A, { ok: false, error: "no" })).toEqual({
			text: "socks5://p:1",
			error: "no",
		});
	});
	it("shows the new stored value when reverted while saving", () => {
		expect(settleSave(URL_A, "p:1", URL_A, { ok: true, setting: "http://p:1/" })).toEqual({
			text: "http://p:1/",
			error: undefined,
		});
		expect(settleSave(URL_A, "ftp://p", URL_A, { ok: false, error: "no" })).toEqual({
			text: URL_A,
			error: undefined,
		});
	});
	it("keeps what was typed while saving", () => {
		expect(settleSave("p:12", "p:1", URL_A, { ok: true, setting: "http://p:1/" })).toEqual({
			text: "p:12",
			error: undefined,
		});
		expect(settleSave("p:12", "ftp://p", URL_A, { ok: false, error: "no" })).toEqual({
			text: "p:12",
			error: undefined,
		});
	});
});

describe("describeEffective", () => {
	it("names the Settings source", () => {
		expect(
			describeEffective({
				source: "setting",
				url: "http://127.0.0.1:3128/",
				noProxy: null,
				bypassedByNoProxy: false,
				host: null,
				skipped: [],
			}),
		).toBe("Using http://127.0.0.1:3128/ from Settings");
	});
	it("names an env var", () => {
		expect(
			describeEffective({
				source: "env:HTTPS_PROXY",
				url: "http://p:1/",
				noProxy: null,
				bypassedByNoProxy: false,
				host: null,
				skipped: [],
			}),
		).toBe("Using http://p:1/ from $HTTPS_PROXY");
	});
	it("says when NO_PROXY skips the proxy", () => {
		expect(
			describeEffective({
				source: "env:HTTPS_PROXY",
				url: "http://p:1/",
				noProxy: "github.com",
				bypassedByNoProxy: true,
				host: "github.com",
				skipped: [],
			}),
		).toContain("skipped for github.com because of NO_PROXY");
	});
	it("names the host and skipped values", () => {
		const out = describeEffective({
			source: "env:HTTPS_PROXY",
			url: "http://p:1/",
			noProxy: "x",
			bypassedByNoProxy: true,
			host: "example.org",
			skipped: ["a", "b"],
		});
		expect(out).toContain("skipped for example.org because");
		expect(out).toContain("ignored invalid: a, b");
	});
	it("explains the system fallback", () => {
		expect(
			describeEffective({
				source: "system",
				url: null,
				noProxy: null,
				bypassedByNoProxy: false,
				host: null,
				skipped: [],
			}),
		).toContain("PAC files are not evaluated");
	});
});

describe("formatFailure", () => {
	const d = (chain: string[]): UpdaterDiagnosisDto => ({
		url: "https://x",
		effective: {
			source: "setting",
			url: "http://p:1/",
			noProxy: null,
			bypassedByNoProxy: false,
			host: null,
			skipped: [],
		},
		ok: false,
		status: null,
		chain,
	});
	it("returns only the message without a diagnosis", () => {
		expect(formatFailure("boom", null)).toEqual(["Update failed: boom"]);
	});
	it("adds cause and proxy lines", () => {
		expect(formatFailure("boom", d(["a", "b"]))).toEqual([
			"Update failed: boom",
			"Cause: a → b",
			"Using http://p:1/ from Settings",
		]);
	});
	it("omits an empty chain", () => {
		expect(formatFailure("boom", d([]))).toHaveLength(2);
	});
});

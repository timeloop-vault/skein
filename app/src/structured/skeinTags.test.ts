import { describe, expect, it } from "vitest";
import { historyTruncated, startFailedCode, startFailedMessage } from "./skeinTags.ts";
import type { JsonValue } from "./types.ts";

const malformed: (JsonValue | undefined)[] = [undefined, null, 7, "x", [], {}, { other: 1 }];

describe("skein tag parsers", () => {
	it("reads the truncated flag, false when missing or malformed", () => {
		expect(historyTruncated({ truncated: true })).toBe(true);
		expect(historyTruncated({ truncated: "yes" })).toBe(false);
		for (const raw of malformed) expect(historyTruncated(raw)).toBe(false);
	});

	it("reads the failure message, 'unknown reason' when missing or malformed", () => {
		expect(startFailedMessage({ message: "no adapter" })).toBe("no adapter");
		expect(startFailedMessage({ message: 3 })).toBe("unknown reason");
		expect(startFailedMessage({ message: "" })).toBe("unknown reason");
		for (const raw of malformed) expect(startFailedMessage(raw)).toBe("unknown reason");
	});

	it("reads the two folder-trust codes, null for anything else", () => {
		expect(startFailedCode({ code: "folder_untrusted" })).toBe("folder_untrusted");
		expect(startFailedCode({ code: "folder_trust_unreadable" })).toBe("folder_trust_unreadable");
		expect(startFailedCode({ code: "start_failed" })).toBeNull();
		expect(startFailedCode({ code: 3 })).toBeNull();
		for (const raw of malformed) expect(startFailedCode(raw)).toBeNull();
	});
});

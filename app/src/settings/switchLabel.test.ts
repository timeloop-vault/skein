import { describe, expect, it } from "vitest";
import { switchLabelId } from "./switchLabel.ts";

describe("switchLabelId", () => {
	it("derives the label id from the switch id", () => {
		expect(switchLabelId("sk-notify-badge")).toBe("sk-notify-badge-label");
	});

	it("differs from the switch id, so the ids never collide", () => {
		expect(switchLabelId("x")).not.toBe("x");
	});
});

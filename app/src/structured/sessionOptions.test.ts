import { describe, expect, it } from "vitest";
import {
	applyCurrentMode,
	droppedOptionText,
	MODE_OPTION_ID,
	MODEL_OPTION_ID,
	optionById,
	pickerModel,
} from "./sessionOptions.ts";
import type { ConfigOption } from "./types.ts";

const mode: ConfigOption = {
	id: "mode",
	name: "Mode",
	currentValue: "default",
	options: [
		{ value: "default", name: "Default", description: "Ask first" },
		{ value: "bypassPermissions", name: "Bypass" },
	],
};
const model: ConfigOption = {
	id: "model",
	name: "Model",
	currentValue: "opus",
	options: [
		{ value: "opus", name: "Opus" },
		{ value: "sonnet", name: "Sonnet" },
	],
};
const empty: ConfigOption = { id: "fast", name: "Fast", currentValue: "off", options: [] };

describe("ids", () => {
	it("are the wire ids", () => {
		expect([MODE_OPTION_ID, MODEL_OPTION_ID]).toEqual(["mode", "model"]);
	});
});

describe("applyCurrentMode", () => {
	it("patches the mode entry only", () => {
		const out = applyCurrentMode([mode, model], "bypassPermissions");
		expect(out[0]?.currentValue).toBe("bypassPermissions");
		expect(out[1]).toBe(model);
		expect(mode.currentValue).toBe("default");
	});
	it("returns the same list without a mode entry", () => {
		const list = [model];
		expect(applyCurrentMode(list, "plan")).toBe(list);
		expect(applyCurrentMode([], "plan")).toEqual([]);
	});
});

describe("optionById", () => {
	it("finds or returns undefined", () => {
		expect(optionById([mode, model], "model")).toBe(model);
		expect(optionById([mode], "model")).toBeUndefined();
	});
});

describe("droppedOptionText", () => {
	it("uses the option's and the values' names", () => {
		const notice = { configId: "model", value: "sonnet", current: "opus" };
		expect(droppedOptionText(notice, [mode, model])).toBe(
			"Saved model Sonnet is no longer available. Using Opus.",
		);
	});
	it("falls back to the raw values and names the default without `current`", () => {
		expect(droppedOptionText({ configId: "model", value: "old-1" }, [model])).toBe(
			"Saved model old-1 is no longer available. Using the default.",
		);
		expect(droppedOptionText({ configId: "model", value: "old-1", current: "x-2" }, [model])).toBe(
			"Saved model old-1 is no longer available. Using x-2.",
		);
	});
	it("uses the id of an option the list does not have", () => {
		expect(droppedOptionText({ configId: "effort", value: "max" }, [model])).toBe(
			"Saved effort max is no longer available. Using the default.",
		);
	});
});

describe("pickerModel", () => {
	it("is null when absent or without values", () => {
		expect(pickerModel([mode], "model")).toBeNull();
		expect(pickerModel([empty], "fast")).toBeNull();
		expect(pickerModel([], "mode")).toBeNull();
	});
	it("labels with the current value's name and flags current", () => {
		const p = pickerModel([model], "model");
		expect(p).toEqual({
			id: "model",
			label: "Opus",
			current: "opus",
			items: [
				{ value: "opus", name: "Opus", current: true, warn: false },
				{ value: "sonnet", name: "Sonnet", current: false, warn: false },
			],
		});
	});
	it("falls back to the raw value when the current value is not listed", () => {
		const p = pickerModel([{ ...model, currentValue: "mystery" }], "model");
		expect(p?.label).toBe("mystery");
		expect(p?.items.some((i) => i.current)).toBe(false);
	});
	it("warns only for the bypass mode value and keeps descriptions", () => {
		const p = pickerModel([mode], "mode");
		expect(p?.items.map((i) => i.warn)).toEqual([false, true]);
		expect(p?.items[0]?.description).toBe("Ask first");
		expect(p?.items[1]).not.toHaveProperty("description");
		const other = pickerModel(
			[{ ...model, options: [{ value: "bypassPermissions", name: "x" }] }],
			"model",
		);
		expect(other?.items[0]?.warn).toBe(false);
	});
});

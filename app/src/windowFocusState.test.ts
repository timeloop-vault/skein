import { describe, expect, it } from "vitest";
import { createWindowFocusState } from "./windowFocusState.ts";

describe("window focus state", () => {
	it("applies the first read when no event came", () => {
		const state = createWindowFocusState(false);
		state.applyInitial(true);
		expect(state.current()).toBe(true);
	});

	it("keeps an event that arrived before the first read", () => {
		const state = createWindowFocusState(true);
		state.applyEvent(false);
		state.applyInitial(true);
		expect(state.current()).toBe(false);
	});

	it("lets an event after the first read win", () => {
		const state = createWindowFocusState(false);
		state.applyInitial(true);
		state.applyEvent(false);
		expect(state.current()).toBe(false);
	});

	it("follows a focus event after a first read of false", () => {
		const state = createWindowFocusState(true);
		state.applyInitial(false);
		expect(state.current()).toBe(false);
		state.applyEvent(true);
		expect(state.current()).toBe(true);
	});
});

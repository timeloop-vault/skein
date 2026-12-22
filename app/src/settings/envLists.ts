// Pure logic behind the Environment page's expanding lists and PATH box (#1049).

import type { EnvProfile, EnvVar } from "../types.ts";

/** The PATH box's text: one directory per line, in order. */
export const pathDirsToText = (dirs: readonly string[]): string => dirs.join("\n");

/** Lossless while typing: blank lines stay until Save drops them. */
export const textToPathDirs = (text: string): string[] => (text === "" ? [] : text.split(/\r?\n/));

/** The PATH box's height in lines. */
export const pathRows = (dirs: readonly string[]): number => Math.min(8, Math.max(2, dirs.length));

export const profileSummary = (profile: EnvProfile, active: boolean): string => {
	const n = profile.vars.length;
	const count = n === 0 ? "No variables" : n === 1 ? "1 variable" : `${n} variables`;
	if (!active) return count;
	return `Active · ${n === 0 ? count.toLowerCase() : count}`;
};

export const variableSummary = (v: EnvVar): string => (v.value === "" ? "(empty)" : v.value);

/** A list's one expanded entry; `added` asks for its name field to be focused. */
export type OpenEntry = { index: number; added: boolean } | null;

export const toggleOpen = (open: OpenEntry, index: number): OpenEntry =>
	open?.index === index ? null : { index, added: false };

/** Entries are keyed by index, so a removal above the open one moves it up. */
export const openAfterRemove = (open: OpenEntry, removed: number): OpenEntry => {
	if (!open || open.index === removed) return null;
	return open.index > removed ? { ...open, index: open.index - 1 } : open;
};

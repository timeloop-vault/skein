// A line diff of two texts, for the Edit/Write rows of the structured view.
// The agent sends old and new text, not a patch, so the lines are derived here.

import type { DiffLine } from "../liveContext/diff.ts";

/** Past this many lines on either side the diff is all-delete then all-add. */
export const DIFF_LINE_CAP = 2000;

function splitLines(text: string): string[] {
	if (text === "") return [];
	const lines = text.split(/\r?\n/);
	if (lines[lines.length - 1] === "") lines.pop();
	return lines;
}

/** Full line diff (context included). `oldText` undefined = a new file. */
export function diffLines(oldText: string | undefined, newText: string): DiffLine[] {
	const a = splitLines(oldText ?? "");
	const b = splitLines(newText);
	const out: DiffLine[] = [];
	let o = 1;
	let n = 1;
	const ctx = (c: string) =>
		out.push({ kind: "context", content: c, oldLineno: o++, newLineno: n++ });
	const del = (c: string) => out.push({ kind: "delete", content: c, oldLineno: o++ });
	const add = (c: string) => out.push({ kind: "add", content: c, newLineno: n++ });

	let start = 0;
	while (start < a.length && start < b.length && a[start] === b[start]) start++;
	let endA = a.length;
	let endB = b.length;
	while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
		endA--;
		endB--;
	}
	for (let i = 0; i < start; i++) ctx(a[i] ?? "");

	const midA = a.slice(start, endA);
	const midB = b.slice(start, endB);
	if (midA.length > DIFF_LINE_CAP || midB.length > DIFF_LINE_CAP) {
		for (const l of midA) del(l);
		for (const l of midB) add(l);
	} else {
		const w = midB.length + 1;
		// lcs[i * w + j] = LCS length of midA[i..] and midB[j..]
		const lcs = new Uint16Array((midA.length + 1) * w);
		for (let i = midA.length - 1; i >= 0; i--) {
			for (let j = midB.length - 1; j >= 0; j--) {
				lcs[i * w + j] =
					midA[i] === midB[j]
						? (lcs[(i + 1) * w + j + 1] ?? 0) + 1
						: Math.max(lcs[(i + 1) * w + j] ?? 0, lcs[i * w + j + 1] ?? 0);
			}
		}
		let i = 0;
		let j = 0;
		while (i < midA.length || j < midB.length) {
			if (i < midA.length && j < midB.length && midA[i] === midB[j]) {
				ctx(midA[i] ?? "");
				i++;
				j++;
			} else if (
				j >= midB.length ||
				(i < midA.length && (lcs[(i + 1) * w + j] ?? 0) >= (lcs[i * w + j + 1] ?? 0))
			) {
				del(midA[i] ?? "");
				i++;
			} else {
				add(midB[j] ?? "");
				j++;
			}
		}
	}
	for (let i = endA; i < a.length; i++) ctx(a[i] ?? "");
	return out;
}

export function diffCounts(lines: DiffLine[]): { additions: number; deletions: number } {
	let additions = 0;
	let deletions = 0;
	for (const l of lines) {
		if (l.kind === "add") additions++;
		else if (l.kind === "delete") deletions++;
	}
	return { additions, deletions };
}

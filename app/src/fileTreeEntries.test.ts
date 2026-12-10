import { describe, expect, it } from "vitest";
import { type DirEntryDto, visibleEntries } from "./fileTreeEntries.ts";

const e = (
	name: string,
	kind: DirEntryDto["kind"] = "file",
	mtimeSecs: number | null = 0,
): DirEntryDto => ({ name, kind, size: 1, mtimeSecs });

const names = (l: DirEntryDto[]) => l.map((x) => x.name);

describe("visibleEntries", () => {
	it("keeps dotfiles", () => {
		const out = visibleEntries([e(".gitignore"), e(".github", "dir"), e(".env.example")]);
		expect(names(out).sort()).toEqual([".env.example", ".github", ".gitignore"]);
	});

	it("drops .git whether dir or file", () => {
		expect(names(visibleEntries([e(".git", "dir"), e("a")]))).toEqual(["a"]);
		expect(names(visibleEntries([e(".git", "file"), e("a")]))).toEqual(["a"]);
	});

	it("keeps names that merely start with .git", () => {
		const out = visibleEntries([e(".gitkeep"), e(".git-blame-ignore-revs")]);
		expect(out).toHaveLength(2);
	});

	it("sorts dirs first, then mtime descending, dotfiles mixed in", () => {
		const out = visibleEntries([
			e("old.txt", "file", 1),
			e(".new", "file", 9),
			e("src", "dir", 2),
			e(".github", "dir", 5),
			e("none", "file", null),
		]);
		expect(names(out)).toEqual([".github", "src", ".new", "old.txt", "none"]);
	});

	it("does not mutate the input", () => {
		const input = [e("b", "file", 1), e(".git", "dir"), e("a", "dir", 0)];
		const copy = [...input];
		visibleEntries(input);
		expect(input).toEqual(copy);
	});
});

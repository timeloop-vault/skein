// Which entries the Files tree shows, and in what order (#782).
//
// Dotfiles are shown: `.gitignore`, `.github/`, `.env.example` are things
// people edit. Only `.git` is hidden, at every level and whatever its kind
// (a worktree's `.git` is a file): it is Skein's own plumbing, not content.

export interface DirEntryDto {
	name: string;
	kind: "file" | "dir" | "symlink";
	size: number;
	mtimeSecs: number | null;
}

/** Drop `.git`, then sort: dirs first, then mtime descending (missing = 0).
 *  Does not mutate `list`. */
export const visibleEntries = (list: DirEntryDto[]): DirEntryDto[] =>
	list
		.filter((e) => e.name !== ".git")
		.sort((a, b) => {
			const aIsDir = a.kind === "dir";
			const bIsDir = b.kind === "dir";
			if (aIsDir !== bIsDir) return aIsDir ? -1 : 1;
			const am = a.mtimeSecs ?? 0;
			const bm = b.mtimeSecs ?? 0;
			return bm - am;
		});

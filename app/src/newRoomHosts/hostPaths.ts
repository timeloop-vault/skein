// Path checks for paths on ANOTHER machine (#990). String-only: never touches
// disk and never uses Node `path`, since the host's path style may differ.

const trimSeps = (p: string): string => {
	const t = p.replace(/[\\/]+$/, "");
	return t === "" ? p.slice(0, 1) : t;
};

const norm = (p: string): string => p.replace(/\\/g, "/");

/** True when `path` equals `root` or lies below it. Separators `/` and `\` are
 *  the same, trailing ones are ignored, comparison is case-sensitive. */
export function isUnderRoot(root: string, path: string): boolean {
	const r = norm(trimSeps(root));
	const p = norm(trimSeps(path));
	if (r === "" || p === "") return false;
	if (p === r) return true;
	return p.startsWith(r.endsWith("/") ? r : `${r}/`);
}

export function worktreeOutsideRootMessage(root: string): string {
	return `The worktree folder would fall outside this host's workspace root (${root}). Use the current branch instead.`;
}

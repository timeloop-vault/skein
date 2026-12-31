// Path checks for paths on ANOTHER machine (#990). String-only: never touches
// disk and never uses Node `path`, since the host's path style may differ.

import type { HostOs } from "../daemonState.ts";

const trimSeps = (p: string): string => {
	const t = p.replace(/[\\/]+$/, "");
	return t === "" ? p.slice(0, 1) : t;
};

const norm = (p: string): string => p.replace(/\\/g, "/");

/** Whether paths on the daemon that owns `root` compare without regard to
 *  case (#1209). An older daemon does not send its `os`, so for an unknown one
 *  the root's own shape decides: a drive letter or a `\\` prefix (which covers
 *  the verbatim `\\?\`) only occurs on Windows. */
export function pathsIgnoreCase(os: HostOs | undefined, root: string): boolean {
	if (os !== undefined) return os === "windows";
	return /^([A-Za-z]:|\\\\)/.test(root);
}

/** `path` as it compares. A Windows daemon spells some folders (device-like
 *  names, over 260 characters) with the verbatim prefix: `\\?\C:\x` reads as
 *  `C:\x` and `\\?\UNC\server\share` as `\\server\share`. For comparison only,
 *  and only for Windows paths: never send the result to a daemon. */
export function comparablePath(path: string, windows: boolean): string {
	if (!windows) return path;
	return path.replace(/^\\\\\?\\UNC\\/i, "\\\\").replace(/^\\\\\?\\(?=[A-Za-z]:)/, "");
}

/** True when `path` equals `root` or lies below it. Separators `/` and `\` are
 *  the same, trailing ones are ignored, case is ignored only for a Windows
 *  daemon (`pathsIgnoreCase`), as is the verbatim prefix (`comparablePath`). */
export function isUnderRoot(root: string, path: string, os?: HostOs): boolean {
	const ignoreCase = pathsIgnoreCase(os, root);
	const fold = (s: string): string => (ignoreCase ? s.toLowerCase() : s);
	const key = (s: string): string => fold(norm(trimSeps(comparablePath(s, ignoreCase))));
	const r = key(root);
	const p = key(path);
	if (r === "" || p === "") return false;
	if (p === r) return true;
	return p.startsWith(r.endsWith("/") ? r : `${r}/`);
}

export function worktreeOutsideRootMessage(root: string): string {
	return `The worktree folder would fall outside this host's workspace root (${root}). Use the current branch instead.`;
}

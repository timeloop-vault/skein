// Pure decisions behind the New room host picker (#990). No React, no Tauri;
// host paths are strings from another machine.

import type { DaemonId } from "../daemonKeys.ts";
import type { HostOs } from "../daemonState.ts";
import { noRootHelp } from "../hosts/noRootText.ts";
import { type HostOption, NO_ROOT_REASON } from "./hostOptions.ts";
import { isUnderRoot, worktreeOutsideRootMessage } from "./hostPaths.ts";

/** The folder the field starts with for a target. A path from one host is
 *  never carried to another: a remote host gets its own last folder when it
 *  is under the root, else the root; the local daemon gets its own last
 *  folder, else the default. `""` while a remote root is not known yet. */
export function startingFolder(input: {
	option: HostOption | undefined;
	/** The target's own remembered last folder (scoped memory). */
	last: string | null;
	/** The local daemon's default folder. */
	localDefault: string;
}): string {
	const { option, last, localDefault } = input;
	if (option === undefined || option.isLocal) return last || localDefault;
	const root = option.root;
	if (root === undefined) return "";
	return last && isUnderRoot(root, last, option.os) ? last : root;
}

/** The worktree proposal falls outside a remote host's workspace root. */
export function worktreeRootProblem(input: {
	remoteRoot: string | undefined;
	remoteOs?: HostOs | undefined;
	branchMode: "worktree" | "current";
	worktreePath: string;
}): string | null {
	const { remoteRoot, remoteOs, branchMode, worktreePath } = input;
	if (remoteRoot === undefined || branchMode !== "worktree" || worktreePath === "") return null;
	return isUnderRoot(remoteRoot, worktreePath, remoteOs)
		? null
		: worktreeOutsideRootMessage(remoteRoot);
}

export const HOST_GONE = "This host is no longer available.";

/** Why the selected target cannot take a room, or null when it can. `null`
 *  target = the local id is not known yet; nothing to check. */
export function targetProblem(
	options: readonly HostOption[],
	target: DaemonId | null,
): string | null {
	if (target === null) return null;
	const option = options.find((o) => o.daemon === target);
	if (option === undefined) return HOST_GONE;
	if (!option.disabled) return null;
	if (option.reason === NO_ROOT_REASON) return noRootHelp([option.label]);
	return option.reason ?? "This host is not available.";
}

/** The picker's option text: a disabled host names its reason. */
export function optionText(o: HostOption): string {
	return o.disabled && o.reason ? `${o.label} (${o.reason})` : o.label;
}

/** The help under the picker for hosts it lists as having no workspace root,
 *  which cannot be picked; null when there are none. */
export function noRootHint(options: readonly HostOption[]): string | null {
	const names = options.filter((o) => o.reason === NO_ROOT_REASON).map((o) => o.label);
	return names.length > 0 ? noRootHelp(names) : null;
}

const SCOPE_WORDING: ReadonlyArray<readonly [string, string]> = [
	["no_workspace_root", "This host has no workspace folder set up."],
	["outside_workspace_root", "That folder is outside this host's workspace root."],
	["outside_remote_scope", "That folder is outside this host's workspace root."],
];

/** Plain wording when a host refused a path for scope, else `text` unchanged.
 *  The code may stand alone or sit inside a longer message. */
export function pathScopeWording(text: string): string {
	for (const [code, words] of SCOPE_WORDING) {
		if (text.includes(code)) return words;
	}
	return text;
}

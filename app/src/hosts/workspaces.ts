// The daemon's `workspaces` requests (#981, #990): the host's workspace root,
// its checkouts and its sub-folders. Mirrors skein-proto's workspaces.rs.

import { invoke } from "@tauri-apps/api/core";
import type { DaemonId } from "../daemonKeys";

export interface WorkspaceEntry {
	path: string;
	name: string;
	headBranch?: string;
}

export interface WorkspaceList {
	/** Absent when the daemon runs without a workspace root. */
	root: string | null;
	entries: WorkspaceEntry[];
	truncated: boolean;
}

export interface BrowseEntry {
	name: string;
	path: string;
}

export interface WorkspaceBrowse {
	path: string;
	entries: BrowseEntry[];
}

export const listWorkspaces = (daemon: DaemonId): Promise<WorkspaceList> =>
	invoke<WorkspaceList>("workspaces_list", { daemon });

export const browseWorkspace = (daemon: DaemonId, path: string): Promise<WorkspaceBrowse> =>
	invoke<WorkspaceBrowse>("workspaces_browse", { daemon, path });

const REFUSALS: Record<string, string> = {
	no_workspace_root: "This host has no workspace folder set up.",
	not_absolute: "That path is not absolute.",
	not_found: "That folder does not exist on the host.",
	outside_workspace_root: "That folder is outside the host's workspace folder.",
	outside_remote_scope: "That folder is outside this host's workspace root.",
	not_a_directory: "That path is not a folder.",
};

/** Short wording for a rejected `workspaces_browse`: the daemon sends a bare
 *  refusal code; anything else falls back to its raw message. */
export function browseRefusal(err: unknown): string {
	const text = (err instanceof Error ? err.message : String(err)).trim();
	return REFUSALS[text] ?? text;
}

const trimSeps = (p: string): string => {
	const t = p.replace(/[\\/]+$/, "");
	return t === "" ? p.slice(0, 1) : t;
};

const norm = (p: string): string => p.replace(/\\/g, "/");

/** The parent folder of `path`, staying at or under `root`; null at the root
 *  or outside it. String-only: the host's path style may differ from ours. */
export function parentWithinRoot(root: string, path: string): string | null {
	const r = trimSeps(root);
	const p = trimSeps(path);
	const rn = norm(r);
	const pn = norm(p);
	if (pn === rn || !pn.startsWith(rn.endsWith("/") ? rn : `${rn}/`)) return null;
	const cut = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
	if (cut < 0) return null;
	const parent = p.slice(0, cut);
	if (norm(parent).length < rn.length) return r;
	return parent === "" ? r : parent;
}

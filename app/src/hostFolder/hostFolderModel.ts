// State of the remote folder picker (#990): pure transitions, no I/O. Paths
// are the HOST's paths: compared and cut as strings only (`parentWithinRoot`),
// never normalized or looked up on the local disk.

import type { HostOs } from "../daemonState";
import { type BrowseEntry, parentWithinRoot, type WorkspaceEntry } from "../hosts/workspaces";
import { isUnderRoot } from "../newRoomHosts/hostPaths";

export type ListState =
	| { status: "loading" }
	| {
			status: "loaded";
			/** Null: the host runs without a workspace root. */
			root: string | null;
			entries: WorkspaceEntry[];
			truncated: boolean;
	  }
	| { status: "refused"; message: string };

export type BrowseState =
	| { status: "idle" }
	| { status: "loading"; path: string }
	| { status: "loaded"; path: string; entries: BrowseEntry[] }
	| { status: "refused"; path: string; message: string };

export interface PickerState {
	view: "workspaces" | "browse";
	list: ListState;
	browse: BrowseState;
	/** Where Browse starts when it is under the root. */
	initialPath: string | undefined;
	/** The host's system, from when the list loaded; decides path case. */
	os: HostOs | undefined;
}

export type PickerAction =
	| {
			type: "listLoaded";
			root: string | null;
			entries: WorkspaceEntry[];
			truncated: boolean;
			os?: HostOs | undefined;
	  }
	| { type: "listRefused"; message: string }
	| { type: "showWorkspaces" }
	| { type: "showBrowse" }
	| { type: "enter"; path: string }
	| { type: "up" }
	| { type: "browseLoaded"; path: string; entries: BrowseEntry[] }
	| { type: "browseRefused"; path: string; message: string };

export const initialState = (initialPath?: string): PickerState => ({
	view: "workspaces",
	list: { status: "loading" },
	browse: { status: "idle" },
	initialPath,
	os: undefined,
});

export { isUnderRoot };

/** The workspace root, once the list has loaded and the host has one. */
export const rootOf = (state: PickerState): string | null =>
	state.list.status === "loaded" ? state.list.root : null;

/** The folder "Use this folder" would pick, or null when none is open. */
export const currentFolder = (state: PickerState): string | null =>
	state.view === "browse" && state.browse.status !== "idle" ? state.browse.path : null;

/** The folder to go up to, never above the root. */
export const upTarget = (state: PickerState): string | null => {
	const root = rootOf(state);
	const path = currentFolder(state);
	return root === null || path === null ? null : parentWithinRoot(root, path, state.os);
};

const open = (path: string): BrowseState => ({ status: "loading", path });

export function pickerReducer(state: PickerState, action: PickerAction): PickerState {
	switch (action.type) {
		case "listLoaded":
			return {
				...state,
				os: action.os,
				list: {
					status: "loaded",
					root: action.root,
					entries: action.entries,
					truncated: action.truncated,
				},
			};
		case "listRefused":
			return { ...state, list: { status: "refused", message: action.message } };
		case "showWorkspaces":
			return { ...state, view: "workspaces" };
		case "showBrowse": {
			const root = rootOf(state);
			if (root === null) return state;
			if (state.browse.status !== "idle") return { ...state, view: "browse" };
			const start =
				state.initialPath !== undefined && isUnderRoot(root, state.initialPath, state.os)
					? state.initialPath
					: root;
			return { ...state, view: "browse", browse: open(start) };
		}
		case "enter":
			return { ...state, view: "browse", browse: open(action.path) };
		case "up": {
			const parent = upTarget(state);
			return parent === null ? state : { ...state, browse: open(parent) };
		}
		case "browseLoaded":
			if (state.browse.status === "idle" || state.browse.path !== action.path) return state;
			return { ...state, browse: { status: "loaded", path: action.path, entries: action.entries } };
		case "browseRefused":
			if (state.browse.status === "idle" || state.browse.path !== action.path) return state;
			return {
				...state,
				browse: { status: "refused", path: action.path, message: action.message },
			};
	}
}

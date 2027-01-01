// Folder picker for a room on another host (#990, D14): the host's checkouts
// first, then a browse view over its workspace root, both answered by that
// host's daemon. Paths shown and returned are the host's, unchanged.

import { useEffect, useReducer } from "react";
import type { DaemonId } from "../daemonKeys";
import { hostsStore } from "../hosts/appHostsStore";
import { hostOs } from "../hosts/hostsModel";
import { browseRefusal, browseWorkspace, listWorkspaces } from "../hosts/workspaces";
import { useFocusRestore } from "../useFocusRestore";
import { BrowseView } from "./BrowseView";
import { currentFolder, initialState, pickerReducer, rootOf, upTarget } from "./hostFolderModel";
import { WorkspacesView } from "./WorkspacesView";
import "../modal.css";
import "./hostFolderPicker.css";

interface HostFolderPickerProps {
	daemon: DaemonId;
	hostLabel?: string;
	/** Where Browse starts, when it is under the host's workspace root. */
	initialPath?: string;
	onPick: (path: string) => void;
	onCancel: () => void;
}

export const HostFolderPicker = ({
	daemon,
	hostLabel,
	initialPath,
	onPick,
	onCancel,
}: HostFolderPickerProps) => {
	useFocusRestore();
	const [state, dispatch] = useReducer(pickerReducer, initialPath, initialState);

	useEffect(() => {
		let live = true;
		listWorkspaces(daemon).then(
			(l) => {
				if (live)
					dispatch({
						type: "listLoaded",
						root: l.root,
						entries: l.entries,
						truncated: l.truncated,
						os: hostOs(hostsStore.getSnapshot().hosts.find((h) => h.daemonId === daemon)),
					});
			},
			(e: unknown) => {
				if (live) dispatch({ type: "listRefused", message: browseRefusal(e) });
			},
		);
		return () => {
			live = false;
		};
	}, [daemon]);

	// Each folder asked for answers on its own; the reducer drops answers for
	// a folder the user has left.
	const browsing = state.browse.status === "idle" ? null : state.browse.path;
	useEffect(() => {
		if (browsing === null) return;
		browseWorkspace(daemon, browsing).then(
			(b) => dispatch({ type: "browseLoaded", path: browsing, entries: b.entries }),
			(e: unknown) =>
				dispatch({ type: "browseRefused", path: browsing, message: browseRefusal(e) }),
		);
	}, [daemon, browsing]);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key !== "Escape") return;
			e.preventDefault();
			onCancel();
		};
		window.addEventListener("keydown", onKey);
		return () => window.removeEventListener("keydown", onKey);
	}, [onCancel]);

	const root = rootOf(state);
	const folder = currentFolder(state);

	return (
		<div className="sk-modal-bg" onClick={onCancel}>
			<div
				className="sk-modal sk-hostfolder"
				role="dialog"
				aria-label="Pick a folder on the host"
				onClick={(e) => e.stopPropagation()}
			>
				<div className="sk-modal-head">
					<h2>Pick a folder{hostLabel ? ` on ${hostLabel}` : " on the host"}</h2>
					<div className="sub">Folders under the host's workspace root</div>
				</div>
				<div className="sk-hostfolder-tabs" role="tablist">
					<button
						type="button"
						role="tab"
						aria-selected={state.view === "workspaces"}
						className={`sk-hostfolder-tab ${state.view === "workspaces" ? "active" : ""}`}
						onClick={() => dispatch({ type: "showWorkspaces" })}
					>
						Checkouts
					</button>
					<button
						type="button"
						role="tab"
						aria-selected={state.view === "browse"}
						className={`sk-hostfolder-tab ${state.view === "browse" ? "active" : ""}`}
						disabled={root === null}
						onClick={() => dispatch({ type: "showBrowse" })}
					>
						Browse
					</button>
				</div>
				<div className="sk-modal-body sk-hostfolder-body">
					{state.view === "workspaces" ? (
						<WorkspacesView
							list={state.list}
							onPick={onPick}
							onBrowse={() => dispatch({ type: "showBrowse" })}
						/>
					) : (
						<BrowseView
							browse={state.browse}
							up={upTarget(state)}
							onUp={() => dispatch({ type: "up" })}
							onEnter={(path) => dispatch({ type: "enter", path })}
						/>
					)}
				</div>
				<div className="sk-modal-foot">
					<button type="button" className="sk-btn" onClick={onCancel}>
						Cancel
					</button>
					{state.view === "browse" ? (
						<button
							type="button"
							className="sk-btn primary"
							disabled={folder === null}
							onClick={() => folder !== null && onPick(folder)}
						>
							Use this folder
						</button>
					) : null}
				</div>
			</div>
		</div>
	);
};

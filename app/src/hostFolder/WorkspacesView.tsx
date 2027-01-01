import { NO_ROOT_CLI, NO_ROOT_FIX } from "../hosts/noRootText.ts";
import type { ListState } from "./hostFolderModel";

interface WorkspacesViewProps {
	list: ListState;
	onPick: (path: string) => void;
	onBrowse: () => void;
}

export const WorkspacesView = ({ list, onPick, onBrowse }: WorkspacesViewProps) => {
	if (list.status === "loading") return <div className="sk-hostfolder-note">Loading…</div>;
	if (list.status === "refused")
		return <div className="sk-hostfolder-note error">{list.message}</div>;
	if (list.root === null) {
		return (
			<div className="sk-hostfolder-note">
				No workspace root on this host. {NO_ROOT_FIX} {NO_ROOT_CLI}
			</div>
		);
	}
	return (
		<>
			<div className="sk-hostfolder-path">{list.root}</div>
			{list.entries.length === 0 ? (
				<div className="sk-hostfolder-note">
					No checkouts found under {list.root}.{" "}
					<button type="button" className="sk-hostfolder-link" onClick={onBrowse}>
						Browse
					</button>{" "}
					to pick any folder.
				</div>
			) : (
				<div className="sk-hostfolder-list">
					{list.entries.map((e) => (
						<button
							key={e.path}
							type="button"
							className="sk-hostfolder-row"
							onClick={() => onPick(e.path)}
						>
							<span className="name">
								{e.name}
								{e.headBranch ? <span className="branch">{e.headBranch}</span> : null}
							</span>
							<span className="path">{e.path}</span>
						</button>
					))}
				</div>
			)}
			{list.truncated ? (
				<div className="sk-hostfolder-note">
					Showing the first {list.entries.length} checkouts. Use Browse for the rest.
				</div>
			) : null}
		</>
	);
};

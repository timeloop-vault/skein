import type { BrowseState } from "./hostFolderModel";

interface BrowseViewProps {
	browse: BrowseState;
	/** The folder Up goes to; null at the root. */
	up: string | null;
	onUp: () => void;
	onEnter: (path: string) => void;
}

export const BrowseView = ({ browse, up, onUp, onEnter }: BrowseViewProps) => {
	if (browse.status === "idle") return <div className="sk-hostfolder-note">Loading…</div>;
	return (
		<>
			<div className="sk-hostfolder-pathbar">
				<button type="button" className="sk-hostfolder-up" disabled={up === null} onClick={onUp}>
					Up
				</button>
				<span className="sk-hostfolder-path">{browse.path}</span>
			</div>
			{browse.status === "loading" ? <div className="sk-hostfolder-note">Loading…</div> : null}
			{browse.status === "refused" ? (
				<div className="sk-hostfolder-note error">{browse.message}</div>
			) : null}
			{browse.status === "loaded" && browse.entries.length === 0 ? (
				<div className="sk-hostfolder-note">No sub-folders here.</div>
			) : null}
			{browse.status === "loaded" ? (
				<div className="sk-hostfolder-list">
					{browse.entries.map((e) => (
						<button
							key={e.path}
							type="button"
							className="sk-hostfolder-row"
							onClick={() => onEnter(e.path)}
						>
							<span className="name">{e.name}</span>
						</button>
					))}
				</div>
			) : null}
		</>
	);
};

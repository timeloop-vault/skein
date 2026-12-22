// One prompt in the library: a collapsed header that expands in place.

import { type ReactNode, useId } from "react";
import { SettingsRow } from "../SettingsRows.tsx";

export const PromptRow = ({
	title,
	edited,
	preview,
	description,
	open,
	onToggle,
	children,
}: {
	title: string;
	edited: boolean;
	preview: string;
	/** Shown in place of the preview while open. */
	description: string;
	open: boolean;
	onToggle: () => void;
	/** The fields, mounted only while open. */
	children: ReactNode;
}) => {
	const regionId = useId();
	return (
		<div className="pl-row">
			<SettingsRow
				label={
					<>
						{title}
						{edited && <span className="pl-edited">edited</span>}
					</>
				}
				help={open ? description : <span className="pl-preview">{preview}</span>}
				control={
					<button
						type="button"
						className="sk-btn"
						aria-expanded={open}
						aria-controls={open ? regionId : undefined}
						aria-label={open ? `Done editing ${title}` : `Edit ${title}`}
						onClick={onToggle}
					>
						{open ? "Done" : "Edit"}
					</button>
				}
			/>
			{open && (
				<div className="pl-editor" id={regionId}>
					{children}
				</div>
			)}
		</div>
	);
};

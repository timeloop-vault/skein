// Settings → Rooms: the worktree branch template, a client-local pref (#1037).

import { SettingsCard, SettingsRow } from "./SettingsRows.tsx";
import "./SettingsControls.css";

export const BranchTemplateSettings = ({
	branchTemplate,
	onBranchTemplate,
}: {
	branchTemplate: string;
	onBranchTemplate: (v: string) => void;
}) => (
	<SettingsCard heading="New rooms">
		<SettingsRow
			label="Branch template"
			help="Used for the branch of a new room's worktree. Stored on this computer."
			htmlFor="sk-branch-template"
			control={
				<input
					id="sk-branch-template"
					className="set-text-input set-text-input-inline"
					value={branchTemplate}
					onChange={(e) => onBranchTemplate(e.target.value)}
				/>
			}
		/>
	</SettingsCard>
);

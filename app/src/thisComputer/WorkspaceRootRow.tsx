// The workspace root row of "Accept connections" (#1210).

import { SettingsRow } from "../settings/SettingsRows.tsx";
import { acceptErrorText, START_COMMAND_TEXT } from "./acceptModel.ts";
import type { AcceptControls } from "./useAcceptControls.ts";

export const WorkspaceRootRow = ({ controls }: { controls: AcceptControls }) => {
	const { status } = controls;
	const root = status?.workspaceRoot;
	const locked = status === null || status.workspaceRootSetByStartCommand;
	return (
		<SettingsRow
			label="Workspace root"
			help={
				<>
					The folder that holds your checkouts. Without it, other computers can open existing rooms
					but not create new ones.
					{status?.workspaceRootSetByStartCommand && (
						<span className="set-row-warn">{START_COMMAND_TEXT}</span>
					)}
					{status?.workspaceRootError && (
						<span className="set-row-warn">
							{acceptErrorText(`invalid_workspace_root: ${status.workspaceRootError}`)}
						</span>
					)}
				</>
			}
			control={
				<>
					<span className="set-mono sk-accept-root">{root ?? "Not set"}</span>
					<button
						type="button"
						className="sk-btn"
						disabled={locked}
						onClick={() => void controls.chooseRoot()}
					>
						Choose...
					</button>
					<button
						type="button"
						className="sk-btn"
						// A stored root that is unusable can still be cleared.
						disabled={locked || (!root && !status?.workspaceRootError)}
						onClick={() => void controls.clearRoot()}
					>
						Clear
					</button>
				</>
			}
		/>
	);
};

import { useContext } from "react";
import { DefaultAgentsSettings } from "../../SettingsAgents.tsx";
import { DaemonPage, DaemonTargetContext } from "../daemonTarget.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const AgentsPage = () => {
	const ctx = useContext(DaemonTargetContext);
	return (
		<>
			<SettingsPageHeader
				title="Agents"
				host={ctx?.targetName}
				description="Which agent a new harness starts with."
			/>
			<DaemonPage>
				{(v) => (
					<DefaultAgentsSettings
						defaultAgents={v.defaultAgents}
						onDefaultAgent={v.onDefaultAgent}
						agentCwd={v.agentCwd}
						{...(v.daemon ? { daemon: v.daemon } : {})}
						{...(v.noFolderNote ? { noFolderNote: v.noFolderNote } : {})}
					/>
				)}
			</DaemonPage>
		</>
	);
};

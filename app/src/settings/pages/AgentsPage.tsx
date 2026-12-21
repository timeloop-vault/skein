import { DefaultAgentsSettings } from "../../SettingsAgents.tsx";
import { DaemonPage } from "../daemonTarget.tsx";

export const AgentsPage = () => (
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
);

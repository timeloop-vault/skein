import { useContext } from "react";
import { ContextNudgeRow } from "../../ContextNudgeRow.tsx";
import { ContextSettings } from "../../SettingsAgents.tsx";
import { DaemonPage, DaemonTargetContext } from "../daemonTarget.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const ContextPage = () => {
	const ctx = useContext(DaemonTargetContext);
	return (
		<>
			<SettingsPageHeader
				title="Context"
				host={ctx?.targetName}
				description="When a harness has used too much of its context."
			/>
			<DaemonPage>
				{({ spawnSettings, onSave }) => (
					<>
						<ContextSettings spawnSettings={spawnSettings} onSpawnSettings={onSave} />
						<ContextNudgeRow onSpawnSettings={onSave} />
					</>
				)}
			</DaemonPage>
		</>
	);
};

import { DaemonPage } from "../daemonTarget.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";
import { SettingsTools } from "../SettingsTools.tsx";
import { useTargetName } from "../useTargetName.ts";

export const ToolsPage = () => {
	const host = useTargetName();
	return (
		<>
			<SettingsPageHeader
				title="Tools"
				host={host}
				description="Which Skein tools agents on this daemon can use."
			/>
			<DaemonPage>
				{({ spawnSettings, degraded, onSave }) => (
					<SettingsTools spawnSettings={spawnSettings} degraded={degraded} onSave={onSave} />
				)}
			</DaemonPage>
		</>
	);
};

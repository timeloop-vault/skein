import { DaemonPage } from "../daemonTarget.tsx";
import { SettingsTools } from "../SettingsTools.tsx";

export const ToolsPage = () => (
	<DaemonPage>
		{({ spawnSettings, degraded, onSave }) => (
			<SettingsTools spawnSettings={spawnSettings} degraded={degraded} onSave={onSave} />
		)}
	</DaemonPage>
);

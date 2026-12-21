import { ContextNudgeRow } from "../../ContextNudgeRow.tsx";
import { ContextSettings } from "../../SettingsAgents.tsx";
import { DaemonPage } from "../daemonTarget.tsx";

export const ContextPage = () => (
	<DaemonPage>
		{({ spawnSettings, onSave }) => (
			<>
				<ContextSettings spawnSettings={spawnSettings} onSpawnSettings={onSave} />
				<div className="sk-field">
					<label>Automatic nudges</label>
					<ContextNudgeRow onSpawnSettings={onSave} />
				</div>
			</>
		)}
	</DaemonPage>
);

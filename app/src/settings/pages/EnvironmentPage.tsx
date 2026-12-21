import { SpawnEnvPanel } from "../../SpawnEnvPanel.tsx";
import { DaemonPage } from "../daemonTarget.tsx";

export const EnvironmentPage = ({ envBanner }: { envBanner?: React.ReactNode }) => (
	<DaemonPage>
		{(v, reportEnvDirty) => (
			<div className="sk-field">
				<label>Shell &amp; environment</label>
				{envBanner}
				<SpawnEnvPanel
					settings={v.spawnSettings}
					degraded={v.degraded}
					settingsPath={v.settingsPath}
					onSave={v.onSave}
					onDirtyChange={reportEnvDirty}
				/>
			</div>
		)}
	</DaemonPage>
);

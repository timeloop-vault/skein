import { SpawnEnvPanel } from "../../SpawnEnvPanel.tsx";
import { DaemonPage } from "../daemonTarget.tsx";
import { SettingsInjection } from "../SettingsInjection.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";
import { useTargetName } from "../useTargetName.ts";

export const EnvironmentPage = ({ envBanner }: { envBanner?: React.ReactNode }) => {
	const host = useTargetName();
	return (
		<>
			<SettingsPageHeader
				title="Environment"
				host={host}
				description="What a harness's shell starts with."
			/>
			<DaemonPage>
				{(v, reportEnvDirty) => (
					<>
						{envBanner}
						<SpawnEnvPanel
							settings={v.spawnSettings}
							degraded={v.degraded}
							settingsPath={v.settingsPath}
							onSave={v.onSave}
							onDirtyChange={reportEnvDirty}
						>
							<SettingsInjection
								spawnSettings={v.spawnSettings}
								degraded={v.degraded}
								onSave={v.onSave}
							/>
						</SpawnEnvPanel>
					</>
				)}
			</DaemonPage>
		</>
	);
};

// Settings > Tools (#1040): the MCP tool-group switches, which save on toggle.

import { groupEnabled, TOOL_GROUPS } from "../spawnEnv/toolGroups.ts";
import { useInstantSetting } from "../spawnEnv/useInstantSetting.ts";
import type { SpawnSettings } from "../types.ts";
import { SettingsCard, SettingsPageHeader } from "./SettingsRows.tsx";
import { SettingsSwitch } from "./SettingsSwitch.tsx";
import { useTargetName } from "./useTargetName.ts";

export const SettingsTools = ({
	spawnSettings,
	degraded,
	onSave,
}: {
	spawnSettings: SpawnSettings | null;
	degraded: string | null;
	onSave: (next: SpawnSettings) => Promise<void>;
}) => {
	const { write, busy, error } = useInstantSetting(onSave);
	const host = useTargetName();
	const disabled = spawnSettings === null || degraded !== null || busy;
	return (
		<>
			<SettingsPageHeader
				title="Tools"
				host={host}
				description="Which Skein tools agents on this daemon can use."
			/>
			<p className="sk-help">Running harnesses keep their tool list until restarted.</p>
			{degraded && (
				<div className="sk-env-banner sk-env-err" role="alert">
					{degraded}
				</div>
			)}
			{error && (
				<div className="sk-env-banner sk-env-err" role="alert">
					{error}
				</div>
			)}
			{TOOL_GROUPS.map((g) => (
				<SettingsCard
					key={g.key}
					heading={g.label}
					headingSwitchId={`set-tools-${g.key}`}
					headingControl={
						<SettingsSwitch
							id={`set-tools-${g.key}`}
							checked={spawnSettings ? groupEnabled(spawnSettings, g.key) : false}
							disabled={disabled}
							onChange={(on) =>
								void write((current) => ({
									toolGroups: { ...current.toolGroups, [g.key]: on },
								}))
							}
						/>
					}
				>
					<div className="set-row">
						<div className="set-row-text">
							<span className="set-row-label">{g.note}</span>
							<span className="set-row-help">
								{g.tools.map((t, i) => (
									<span key={t}>
										{i > 0 && ", "}
										<code>{t}</code>
									</span>
								))}
							</span>
						</div>
					</div>
				</SettingsCard>
			))}
		</>
	);
};

// The Environment page's "What Skein injects" card (#1040): the three review
// tool injection switches, which save on toggle.

import { useEffect, useState } from "react";
import { useSettingsInvoke } from "../hosts/settingsDaemon.ts";
import { useInstantSetting } from "../spawnEnv/useInstantSetting.ts";
import type { HarnessConfigStatus, SpawnSettings } from "../types.ts";
import { SettingsCard, SettingsRow } from "./SettingsRows.tsx";
import { SettingsSwitch } from "./SettingsSwitch.tsx";

export const SettingsInjection = ({
	spawnSettings,
	degraded,
	onSave,
}: {
	spawnSettings: SpawnSettings | null;
	degraded: string | null;
	onSave: (next: SpawnSettings) => Promise<void>;
}) => {
	const call = useSettingsInvoke();
	const { write, busy, error: writeError } = useInstantSetting(onSave);
	const [config, setConfig] = useState<HarnessConfigStatus | null>(null);
	const [loadError, setLoadError] = useState<string | null>(null);

	// The shipped bundle resolves once at boot and cannot move while
	// the app runs, so this is read once rather than followed.
	useEffect(() => {
		call<HarnessConfigStatus>("harness_config_status")
			.then(setConfig)
			.catch((err: unknown) => {
				setLoadError(err instanceof Error ? err.message : String(err));
			});
	}, [call]);

	const locked = spawnSettings === null || degraded !== null || busy;
	const error = writeError ?? loadError;
	const profile = config?.hermesProfile ?? "skein";

	return (
		<SettingsCard heading="What Skein injects">
			<SettingsRow help="These switches save when changed." control={null} />
			{config?.error && (
				<div className="sk-env-banner sk-env-err">
					{config.error} — agents in every room will have no review tools.
				</div>
			)}
			{error && (
				<div className="sk-env-banner sk-env-err" role="alert">
					{error}
				</div>
			)}
			<SettingsRow
				label="Claude Code plugin"
				switchId="set-inject-claude"
				help={
					config?.claudePlugin ? (
						<>
							Passed with <code title={config.claudePlugin}>{config.claudeFlag}</code> for that
							session only; nothing is installed.
						</>
					) : (
						"The shipped plugin didn't resolve, so there is nothing to inject."
					)
				}
				control={
					<SettingsSwitch
						id="set-inject-claude"
						checked={spawnSettings?.injectClaudePlugin ?? false}
						disabled={locked || !config?.claudePlugin}
						onChange={(on) => void write(() => ({ injectClaudePlugin: on }))}
					/>
				}
			/>
			<SettingsRow
				label="opencode config"
				switchId="set-inject-opencode"
				help={
					config?.opencodeConfig ? (
						<>
							Turn off to use <code title={config.opencodeConfig}>{config.opencodeVar}</code> for a
							config file of your own.
						</>
					) : (
						"The shipped config didn't resolve, so there is nothing to inject."
					)
				}
				control={
					<SettingsSwitch
						id="set-inject-opencode"
						checked={spawnSettings?.injectOpencodeConfig ?? false}
						disabled={locked || !config?.opencodeConfig}
						onChange={(on) => void write(() => ({ injectOpencodeConfig: on }))}
					/>
				}
			/>
			<SettingsRow
				label="Hermes"
				switchId="set-inject-hermes"
				help={
					<>
						Uses Skein's profile <code>{profile}</code>, which does not read your Hermes{" "}
						<code>.env</code>.
					</>
				}
				control={
					<SettingsSwitch
						id="set-inject-hermes"
						checked={spawnSettings?.injectHermesConfig ?? false}
						disabled={locked}
						onChange={(on) => void write(() => ({ injectHermesConfig: on }))}
					/>
				}
			/>
		</SettingsCard>
	);
};

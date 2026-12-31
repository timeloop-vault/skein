// Settings > Review: the sign-off requirement, as a default and per project.
// Both save on change.

import type { DaemonId } from "../daemonKeys.ts";
import { localDaemonId } from "../localDaemon.ts";
import {
	type SignoffChoice,
	signoffDefault,
	signoffProjects,
	signoffSupported,
	withProjectSignoff,
} from "../spawnEnv/signoffSettings.ts";
import { useInstantSetting } from "../spawnEnv/useInstantSetting.ts";
import type { Room, SpawnSettings } from "../types.ts";
import { SettingsCard, SettingsRow } from "./SettingsRows.tsx";
import { SettingsSwitch } from "./SettingsSwitch.tsx";
import "./SettingsReview.css";

export const SettingsReview = ({
	rooms,
	daemon,
	spawnSettings,
	degraded,
	onSave,
}: {
	rooms: readonly Room[];
	/** The remote daemon; absent = the local one. */
	daemon: DaemonId | undefined;
	spawnSettings: SpawnSettings | null;
	degraded: string | null;
	onSave: (next: SpawnSettings) => Promise<void>;
}) => {
	const { write, busy, error } = useInstantSetting(onSave);
	const tooOld = spawnSettings !== null && !signoffSupported(spawnSettings);
	const disabled = spawnSettings === null || degraded !== null || busy || tooOld;
	const required = signoffDefault(spawnSettings ?? {});
	const projects = signoffProjects(rooms, daemon ?? localDaemonId(), spawnSettings?.projects);
	const choices: { value: SignoffChoice; label: string }[] = [
		{ value: "default", label: `Default (${required ? "on" : "off"})` },
		{ value: "on", label: "On" },
		{ value: "off", label: "Off" },
	];
	return (
		<>
			{degraded && (
				<div className="set-review-banner sk-env-banner sk-env-err" role="alert">
					{degraded}
				</div>
			)}
			{tooOld && (
				<div className="set-review-banner sk-env-banner sk-env-warn" role="alert">
					This Skein daemon is too old to store this setting. Update it first.
					{daemon !== undefined && (
						<>
							{" "}
							Run <code>skeind update</code> on that host.
						</>
					)}
				</div>
			)}
			{error && (
				<div className="set-review-banner sk-env-banner sk-env-err" role="alert">
					{error}
				</div>
			)}
			<SettingsCard heading="Default">
				<SettingsRow
					label="Require sign-off"
					switchId="set-signoff-required"
					help="When off, Skein shows no sign-off warnings and agents are told a sign-off is not required. They still need your OK in chat before they land work. Comments and diffs work as before."
					control={
						<SettingsSwitch
							id="set-signoff-required"
							checked={spawnSettings !== null && required}
							disabled={disabled}
							onChange={(on) => void write(() => ({ signoffRequired: on }))}
						/>
					}
				/>
			</SettingsCard>
			<SettingsCard heading="Projects">
				<SettingsRow
					help="All copies of a repository on this daemon, including forks, share one choice."
					control={null}
				/>
				{projects.length === 0 && <SettingsRow help="No projects yet." control={null} />}
				{projects.map((p, i) => (
					<SettingsRow
						key={p.keys.join(" ")}
						labelId={`set-signoff-project-${i}`}
						label={p.name}
						help={
							<span className="set-review-path">
								{p.paths.join(", ")}
								{p.stale && " (no room uses it any more)"}
							</span>
						}
						control={
							<div className="set-seg" role="group" aria-labelledby={`set-signoff-project-${i}`}>
								{choices.map((c) => (
									<button
										key={c.value}
										type="button"
										aria-pressed={p.choice === c.value}
										disabled={disabled}
										onClick={() =>
											void write((current) => ({
												projects: withProjectSignoff(current.projects, p, c.value),
											}))
										}
									>
										{c.label}
									</button>
								))}
							</div>
						}
					/>
				))}
			</SettingsCard>
		</>
	);
};

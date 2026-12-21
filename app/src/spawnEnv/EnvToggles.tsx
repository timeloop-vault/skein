import { SettingsRow } from "../settings/SettingsRows.tsx";
import { SettingsSwitch } from "../settings/SettingsSwitch.tsx";
import type { EnvPreview, SpawnSettings } from "../types.ts";

/** The draft switches: host-terminal stripping, scroll acceleration and
 *  harness priority, as rows of the "Shell and PATH" card. The injection and
 *  tool-group switches save on toggle and live in the Environment page's
 *  injection card and the Tools page. */
export const EnvToggles = ({
	draft,
	setDraft,
	preview,
}: {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
	preview: EnvPreview | null;
}) => (
	<>
		<SettingsRow
			label="Hide the host terminal from harnesses"
			switchId="set-env-strip"
			help={
				<>
					Stops markers like TERM_PROGRAM and TMUX leaking into agent CLIs.
					{preview && preview.stripped.length > 0 && (
						<> Currently hiding: {preview.stripped.join(", ")}.</>
					)}
				</>
			}
			control={
				<SettingsSwitch
					id="set-env-strip"
					checked={draft.stripHostEnv}
					onChange={(stripHostEnv) => setDraft({ ...draft, stripHostEnv })}
				/>
			}
		/>
		<SettingsRow
			label="Turn off Claude Code's scroll acceleration"
			switchId="set-env-wheel"
			help={
				<>
					Passes <code>--settings {'{"wheelScrollAccelerationEnabled":false}'}</code> to each Claude
					harness, inside Skein only.
				</>
			}
			control={
				<SettingsSwitch
					id="set-env-wheel"
					checked={draft.disableClaudeWheelAcceleration}
					onChange={(disableClaudeWheelAcceleration) =>
						setDraft({ ...draft, disableClaudeWheelAcceleration })
					}
				/>
			}
		/>
		<SettingsRow
			label="Run harnesses at lower CPU priority"
			switchId="set-env-priority"
			help="Below-normal priority (Windows) or nice 10, so a busy build yields to your desktop. Applies to harnesses started after the change; running harnesses keep their priority until restarted."
			control={
				<SettingsSwitch
					id="set-env-priority"
					checked={draft.lowerHarnessPriority}
					onChange={(lowerHarnessPriority) => setDraft({ ...draft, lowerHarnessPriority })}
				/>
			}
		/>
	</>
);

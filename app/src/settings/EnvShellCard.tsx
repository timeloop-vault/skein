// The Environment page's "Shell and PATH" card (#1040): how the environment is
// captured, the shell, extra PATH directories and the three draft switches.

import { CAPTURE_OPTIONS } from "../spawnEnv/constants.ts";
import { EnvToggles } from "../spawnEnv/EnvToggles.tsx";
import { StringList } from "../spawnEnv/lists.tsx";
import type { CaptureMode, EnvPreview, SpawnSettings } from "../types.ts";
import { SettingsCard, SettingsRow } from "./SettingsRows.tsx";

export const EnvShellCard = ({
	draft,
	setDraft,
	preview,
	canProbe,
}: {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
	preview: EnvPreview | null;
	canProbe: boolean;
}) => (
	<SettingsCard heading="Shell and PATH">
		<SettingsRow
			label="How to capture the environment"
			htmlFor="set-env-capture"
			help={
				canProbe
					? CAPTURE_OPTIONS.find((o) => o.value === draft.capture)?.desc
					: "Windows has no login shell to ask. Skein reads your system and user PATH from the registry on every spawn, so a change applies without a reboot."
			}
			control={
				<select
					id="set-env-capture"
					className="sk-select"
					value={draft.capture}
					disabled={!canProbe}
					onChange={(e) => setDraft({ ...draft, capture: e.target.value as CaptureMode })}
				>
					{CAPTURE_OPTIONS.map((o) => (
						<option key={o.value} value={o.value}>
							{o.label}
						</option>
					))}
				</select>
			}
		/>
		<SettingsRow
			label="Shell path"
			htmlFor="set-env-shell"
			help={
				<>
					Absolute path to a shell binary.{" "}
					{canProbe
						? "Asked for your PATH and used by new Shell harnesses."
						: "Used by new Shell harnesses."}{" "}
					Existing harnesses keep the shell they were created with; the Enter-for-shell prompt on an
					exited harness uses the new one. A path that isn't runnable is saved but ignored.
				</>
			}
			control={
				<input
					id="set-env-shell"
					className="sk-input"
					value={draft.shell ?? ""}
					placeholder="Automatic ($SHELL)"
					spellCheck={false}
					onChange={(e) => setDraft({ ...draft, shell: e.target.value })}
				/>
			}
		/>
		<SettingsRow
			wide
			label="Additional PATH directories"
			help={
				<>
					Prepended to the PATH your shell reported. <code>~</code>, <code>$VAR</code> and{" "}
					<code>%VAR%</code> are expanded; directories that don't exist are skipped. Skein never
					replaces the captured PATH.
				</>
			}
			control={
				<StringList
					items={draft.pathPrepend}
					placeholder="~/tools/bin"
					addLabel="Add directory"
					onChange={(pathPrepend) => setDraft({ ...draft, pathPrepend })}
				/>
			}
		/>
		<EnvToggles draft={draft} setDraft={setDraft} preview={preview} />
	</SettingsCard>
);

// The Environment page's "Shell and PATH" card (#1040): how the environment is
// captured, the shell, extra PATH directories and the three draft switches.

import { CAPTURE_OPTIONS } from "../spawnEnv/constants.ts";
import { EnvToggles } from "../spawnEnv/EnvToggles.tsx";
import type { CaptureMode, EnvPreview, SpawnSettings } from "../types.ts";
import { pathDirsToText, pathRows, textToPathDirs } from "./envLists.ts";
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
					: "Windows has no login shell: PATH is read from the registry on every spawn."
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
			help="Used by new Shell harnesses; a path that isn't runnable is saved but ignored."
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
			label="Additional PATH directories"
			htmlFor="set-env-path"
			help={
				<>
					Prepended to your shell's PATH, one directory per line; <code>~</code>, <code>$VAR</code>{" "}
					and <code>%VAR%</code> expand and missing folders are skipped.
				</>
			}
			control={
				<textarea
					id="set-env-path"
					className="sk-input set-env-path"
					value={pathDirsToText(draft.pathPrepend)}
					rows={pathRows(draft.pathPrepend)}
					placeholder="~/tools/bin"
					spellCheck={false}
					wrap="off"
					onChange={(e) => setDraft({ ...draft, pathPrepend: textToPathDirs(e.target.value) })}
				/>
			}
		/>
		<EnvToggles draft={draft} setDraft={setDraft} preview={preview} />
	</SettingsCard>
);

// The Environment page's "Environment variables" card (#1040): variables
// forced into every harness.

import { EnvVarList } from "../spawnEnv/lists.tsx";
import type { SpawnSettings } from "../types.ts";
import { SettingsCard } from "./SettingsRows.tsx";

export const EnvVarsCard = ({
	draft,
	setDraft,
}: {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
}) => (
	<SettingsCard heading="Environment variables">
		<div className="set-env-block">
			<div className="sk-help">
				Forced into every harness, for things a GUI launch loses like <code>JAVA_HOME</code> or{" "}
				<code>NVM_DIR</code>.
			</div>
			<EnvVarList
				items={draft.extraEnv}
				onChange={(extraEnv) => setDraft({ ...draft, extraEnv })}
			/>
		</div>
	</SettingsCard>
);

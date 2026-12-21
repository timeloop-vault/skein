// The Environment page's "Environment profiles" card (#1040): the editor
// itself is EnvProfilesPanel, which edits the page's draft.

import { EnvProfilesPanel } from "../EnvProfilesPanel.tsx";
import type { SpawnSettings } from "../types.ts";
import { SettingsCard } from "./SettingsRows.tsx";

export const EnvProfilesCard = ({
	draft,
	setDraft,
	onRename,
	onDelete,
}: {
	draft: SpawnSettings;
	setDraft: (next: SpawnSettings) => void;
	onRename: (from: string, to: string) => void;
	onDelete: (name: string) => void;
}) => (
	<SettingsCard heading="Environment profiles">
		<EnvProfilesPanel draft={draft} setDraft={setDraft} onRename={onRename} onDelete={onDelete} />
	</SettingsCard>
);

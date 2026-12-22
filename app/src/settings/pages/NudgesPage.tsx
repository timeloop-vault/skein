import { PromptList } from "../prompts/PromptList.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const NudgesPage = () => (
	<>
		<SettingsPageHeader
			title="Prompt library"
			description="Prompts you can send to a harness from the palette and the review header."
		/>
		<PromptList />
	</>
);

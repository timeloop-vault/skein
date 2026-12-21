import { BranchTemplateSettings } from "../BranchTemplateSettings.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const RoomsPage = (p: SettingsDialogProps) => (
	<>
		<SettingsPageHeader title="Rooms" description="Defaults for new rooms." />
		<BranchTemplateSettings
			branchTemplate={p.branchTemplate}
			onBranchTemplate={p.onBranchTemplate}
		/>
	</>
);

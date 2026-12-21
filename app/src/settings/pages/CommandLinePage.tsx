import { CliShimPanel } from "../../CliShimPanel.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";

export const CommandLinePage = () => (
	<>
		<SettingsPageHeader title="Command line" description="Open folders in Skein from a terminal." />
		<CliShimPanel />
	</>
);

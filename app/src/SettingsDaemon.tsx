// Settings > Hosts, "This computer's daemon" card (#800): whether quitting
// Skein also stops the daemon and the harnesses it keeps running.

import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import { SettingsSwitch } from "./settings/SettingsSwitch.tsx";

export const DaemonSettings = ({
	stopOnQuit,
	onChange,
}: {
	stopOnQuit: boolean;
	onChange: (v: boolean) => void;
}) => (
	<SettingsCard heading="This computer's daemon">
		<SettingsRow
			label="Stop the daemon when I quit Skein"
			help="Off keeps running harnesses alive after the window closes."
			switchId="stop-daemon-on-quit"
			control={<SettingsSwitch id="stop-daemon-on-quit" checked={stopOnQuit} onChange={onChange} />}
		/>
	</SettingsCard>
);

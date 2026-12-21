// Settings → the OS-wide Control Center shortcut (#559, rows #1037).

import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import { SettingsSwitch } from "./settings/SettingsSwitch.tsx";
import { GLOBAL_CONTROL_CENTER_LABEL } from "./shortcuts.ts";
import "./settings/SettingsControls.css";

export const GlobalShortcutSettings = ({
	enabled,
	failed,
	onChange,
}: {
	enabled: boolean;
	failed: boolean;
	onChange: (v: boolean) => void;
}) => (
	<SettingsCard heading="System-wide shortcut">
		<SettingsRow
			label="Open the Control Center"
			help={
				<>
					Press <span className="set-mono">{GLOBAL_CONTROL_CENTER_LABEL}</span> from any
					application.
					{enabled && failed && (
						<span className="set-row-warn">
							Couldn't register the shortcut — another app may be using it.
						</span>
					)}
				</>
			}
			switchId="sk-global-cc-shortcut"
			control={<SettingsSwitch id="sk-global-cc-shortcut" checked={enabled} onChange={onChange} />}
		/>
	</SettingsCard>
);

// Settings → Notifications: surface toggles (#12 L5e). Each controls one
// surface independently; defaults are in App.tsx (in-app on, OS off).

import { SettingsCard, SettingsPageHeader, SettingsRow } from "./settings/SettingsRows.tsx";
import { SettingsSwitch } from "./settings/SettingsSwitch.tsx";
import "./settings/SettingsControls.css";

export const NotificationSettings = ({
	notifyBadge,
	notifyToast,
	notifyUrgent,
	notifyOs,
	onNotifyBadge,
	onNotifyToast,
	onNotifyUrgent,
	onNotifyOs,
}: {
	notifyBadge: boolean;
	notifyToast: boolean;
	notifyUrgent: boolean;
	notifyOs: boolean;
	onNotifyBadge: (v: boolean) => void;
	onNotifyToast: (v: boolean) => void;
	onNotifyUrgent: (v: boolean) => void;
	onNotifyOs: (v: boolean) => void;
}) => (
	<>
		<SettingsPageHeader
			title="Notifications"
			description="How Skein tells you a harness needs attention."
		/>
		<SettingsCard heading="When a harness needs you">
			<SettingsRow
				label="Badge on tabs"
				switchId="sk-notify-badge"
				help="A count on the room tab."
				control={
					<SettingsSwitch id="sk-notify-badge" checked={notifyBadge} onChange={onNotifyBadge} />
				}
			/>
			<SettingsRow
				label="Toast"
				switchId="sk-notify-toast"
				help="A card that slides in for a few seconds; click it to jump there."
				control={
					<SettingsSwitch id="sk-notify-toast" checked={notifyToast} onChange={onNotifyToast} />
				}
			/>
			<SettingsRow
				label="Urgent in status bar"
				switchId="sk-notify-urgent"
				help="Points to the room with the most unattended events."
				control={
					<SettingsSwitch id="sk-notify-urgent" checked={notifyUrgent} onChange={onNotifyUrgent} />
				}
			/>
			<SettingsRow
				label="OS notification"
				switchId="sk-notify-os"
				help="A system banner when Skein is not focused. macOS asks for permission the first time."
				control={<SettingsSwitch id="sk-notify-os" checked={notifyOs} onChange={onNotifyOs} />}
			/>
		</SettingsCard>
	</>
);

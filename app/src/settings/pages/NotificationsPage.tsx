import { NotificationSettings } from "../../SettingsNotifications.tsx";
import { VersionNoticeSettings } from "../../SettingsVersionNotice.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";

// Claude Code updates sits here until slice 2 moves it.
export const NotificationsPage = (p: SettingsDialogProps) => (
	<>
		<NotificationSettings
			notifyBadge={p.notifyBadge}
			notifyToast={p.notifyToast}
			notifyUrgent={p.notifyUrgent}
			notifyOs={p.notifyOs}
			onNotifyBadge={p.onNotifyBadge}
			onNotifyToast={p.onNotifyToast}
			onNotifyUrgent={p.onNotifyUrgent}
			onNotifyOs={p.onNotifyOs}
		/>
		<VersionNoticeSettings mode={p.versionNoticeMode} onChange={p.onVersionNoticeMode} />
	</>
);

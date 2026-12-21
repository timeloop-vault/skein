import { GlobalShortcutSettings } from "../../SettingsGlobalShortcut.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";
import { SettingsPageHeader } from "../SettingsRows.tsx";
import { ShortcutList } from "../ShortcutList.tsx";

export const KeyboardPage = (p: SettingsDialogProps) => (
	<>
		<SettingsPageHeader
			title="Keyboard"
			description="One system-wide shortcut, and a reference list."
		/>
		<GlobalShortcutSettings
			enabled={p.globalCcShortcut}
			failed={p.globalCcShortcutFailed}
			onChange={p.onGlobalCcShortcut}
		/>
		<ShortcutList />
	</>
);

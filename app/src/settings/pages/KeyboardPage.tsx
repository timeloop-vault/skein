import { GlobalShortcutSettings } from "../../SettingsGlobalShortcut.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";

export const KeyboardPage = (p: SettingsDialogProps) => (
	<GlobalShortcutSettings
		enabled={p.globalCcShortcut}
		failed={p.globalCcShortcutFailed}
		onChange={p.onGlobalCcShortcut}
	/>
);

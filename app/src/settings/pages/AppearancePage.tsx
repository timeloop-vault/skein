import { AppearanceSettings } from "../../SettingsAppearance.tsx";
import type { SettingsDialogProps } from "../dialogProps.ts";

export const AppearancePage = (p: SettingsDialogProps) => (
	<AppearanceSettings
		theme={p.theme}
		density={p.density}
		fontSize={p.fontSize}
		fontMin={p.fontMin}
		fontMax={p.fontMax}
		chromeFontSize={p.chromeFontSize}
		chromeFontMin={p.chromeFontMin}
		chromeFontMax={p.chromeFontMax}
		onTheme={p.onTheme}
		onDensity={p.onDensity}
		onFontSize={p.onFontSize}
		onChromeFontSize={p.onChromeFontSize}
		copyOnSelect={p.copyOnSelect}
		onCopyOnSelect={p.onCopyOnSelect}
	/>
);

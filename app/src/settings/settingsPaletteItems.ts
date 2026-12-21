// One command palette item per visible Settings page (#1041), built from the
// page registry. Pure, no React.

import type { PaletteItem } from "../CommandPalette.tsx";
import type { SettingsPageDef, SettingsPageId } from "./pages.ts";

/** Today no page is hidden; a page that can be hidden later plugs in here. */
export const noSettingsPageHidden = (_id: SettingsPageId): boolean => false;

export function settingsPaletteItems(
	pages: readonly SettingsPageDef[],
	isHidden: (id: SettingsPageId) => boolean,
	open: (id: SettingsPageId) => void,
): PaletteItem[] {
	return pages
		.filter((p) => !isHidden(p.id))
		.map((p) => ({
			id: `cmd:settings:${p.id}`,
			label: `Settings: ${p.label}`,
			invoke: () => open(p.id),
		}));
}

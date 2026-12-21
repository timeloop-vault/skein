import { isSettingsPageId, type SettingsPageId } from "./pages.ts";

/** The page Settings opens on: the requested one if valid, else Appearance. */
export function initialSettingsPage(requested?: SettingsPageId | undefined): SettingsPageId {
	return isSettingsPageId(requested) ? requested : "appearance";
}

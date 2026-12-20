// Settings opens at the top unless a caller asked for a section (#989). The
// modal mounts only while open, so scrolling once on mount is "once per open".

import { useEffect, useRef } from "react";

export type SettingsSection = "hosts";

/** Ref for the wrapper of `section`; scrolls it into view once after mount
 *  when `initial` names it. */
export const useSettingsSectionScroll = (section: SettingsSection, initial?: SettingsSection) => {
	const ref = useRef<HTMLDivElement>(null);
	// biome-ignore lint/correctness/useExhaustiveDependencies: one shot, on mount
	useEffect(() => {
		if (initial === section) ref.current?.scrollIntoView({ block: "start" });
	}, []);
	return ref;
};

// How Settings gets opened on a page (#1041). The palette items and "Open
// Hosts" ask for a page; every other open (Mod+, the titlebar gear) starts on
// the last page shown in this run. In memory only, first open = Appearance.

import { useCallback, useState } from "react";
import type { PageRequest } from "./dialogProps.ts";
import type { SettingsPageId } from "./pages.ts";

export interface SettingsOpen {
	/** Opens the dialog on `id`, or switches to it when already open. */
	openSettingsPage: (id: SettingsPageId) => void;
	/** Spread into the dialog's props. */
	dialogProps: {
		initialPage: SettingsPageId;
		pageRequest: PageRequest | undefined;
		onPageChange: (id: SettingsPageId) => void;
	};
}

export function useSettingsOpen(setShowSettings: (show: boolean) => void): SettingsOpen {
	const [lastPage, setLastPage] = useState<SettingsPageId>("appearance");
	const [pageRequest, setPageRequest] = useState<PageRequest | undefined>();
	const openSettingsPage = useCallback(
		(page: SettingsPageId) => {
			setLastPage(page);
			setPageRequest((r) => ({ page, seq: (r?.seq ?? 0) + 1 }));
			setShowSettings(true);
		},
		[setShowSettings],
	);
	return {
		openSettingsPage,
		dialogProps: { initialPage: lastPage, pageRequest, onPageChange: setLastPage },
	};
}

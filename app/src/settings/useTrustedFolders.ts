// Loads and edits one daemon's trusted folders (#1134). Mount it once per
// daemon (key the component): a reply for another host then has nowhere to go.

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { withDaemon } from "../hosts/remoteSettingsModel.ts";
import {
	ALREADY_GONE_NOTICE,
	loadSequence,
	removedText,
	removeFailure,
	type TrustedFolder,
	type TrustedFolderList,
	trustedErrorText,
} from "./trustedFoldersModel.ts";

export type TrustedState =
	| { status: "loading" }
	| { status: "error"; message: string }
	| { status: "ready"; list: TrustedFolderList };

/** `daemon` null = the local daemon. */
export function useTrustedFolders(daemon: DaemonId | null) {
	const [state, setState] = useState<TrustedState>({ status: "loading" });
	const [refreshing, setRefreshing] = useState(false);
	const [removing, setRemoving] = useState(false);
	const [notice, setNotice] = useState<string | null>(null);
	const [removeError, setRemoveError] = useState<{ key: string; message: string } | null>(null);

	const alive = useRef(true);
	const [beginLoad] = useState(loadSequence);
	useEffect(() => {
		alive.current = true;
		return () => {
			alive.current = false;
		};
	}, []);

	// Only the newest load may land. True when this one landed a list.
	const load = useCallback(async (): Promise<boolean> => {
		const newest = beginLoad();
		const current = () => alive.current && newest();
		setRefreshing(true);
		// A failed list is replaced by "loading"; a shown one stays meanwhile.
		setState((s) => (s.status === "error" ? { status: "loading" } : s));
		try {
			const list = await invoke<TrustedFolderList>(
				"structured_trusted_folders",
				withDaemon(daemon),
			);
			if (!current()) return false;
			setState({ status: "ready", list });
			return true;
		} catch (e) {
			if (current()) setState({ status: "error", message: trustedErrorText(e) });
			return false;
		} finally {
			if (current()) setRefreshing(false);
		}
	}, [daemon, beginLoad]);

	useEffect(() => {
		void load();
	}, [load]);

	const refresh = useCallback((): void => {
		setNotice(null);
		setRemoveError(null);
		void load();
	}, [load]);

	/** "gone": the row has left the list, or the list could not be reloaded.
	 *  "kept": the removal failed and the row stays. */
	const remove = useCallback(
		async ({ key, folder }: TrustedFolder): Promise<"gone" | "kept"> => {
			setRemoving(true);
			setNotice(null);
			setRemoveError(null);
			try {
				await invoke("structured_trusted_folder_remove", withDaemon(daemon, { key }));
				if (alive.current) setNotice(removedText(folder));
				await load();
				return "gone";
			} catch (e) {
				const failure = removeFailure(e);
				if (failure.kind === "gone") {
					// Says "reloaded", so only once it was.
					if ((await load()) && alive.current) setNotice(ALREADY_GONE_NOTICE);
					return "gone";
				}
				if (alive.current) setRemoveError({ key, message: failure.message });
				return "kept";
			} finally {
				if (alive.current) setRemoving(false);
			}
		},
		[daemon, load],
	);

	return { state, refreshing, removing, notice, removeError, refresh, remove };
}

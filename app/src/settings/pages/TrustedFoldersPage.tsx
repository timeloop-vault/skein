// Settings → Trusted folders (#1134). Reads the target directly (not
// DaemonPage), so it works even when that daemon's settings failed to load.

import { useContext } from "react";
import type { DaemonId } from "../../daemonKeys.ts";
import { DaemonTargetContext } from "../daemonTarget.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";
import { daemonArg } from "../statusModel.ts";
import { TrustedFoldersList } from "../TrustedFoldersList.tsx";
import { TRUST_NOTES, unreachableHosts } from "../trustedFoldersModel.ts";

export const TrustedFoldersPage = () => {
	const ctx = useContext(DaemonTargetContext);
	if (ctx === null) throw new Error("TrustedFoldersPage outside DaemonTargetContext");
	const { targetKey, targetName, hosts } = ctx;
	return (
		<div className="sk-trusted">
			<SettingsPageHeader
				title="Trusted folders"
				host={targetName}
				description="Folders you trusted in Skein for structured Claude sessions."
			/>
			{TRUST_NOTES.map((note) => (
				<p className="sk-help" key={note}>
					{note}
				</p>
			))}
			{unreachableHosts(hosts).map((h) => (
				<p className="sk-help" role="status" key={h.daemonId}>
					{h.text}
				</p>
			))}
			<TrustedFoldersList
				key={targetKey}
				daemon={(daemonArg(targetKey) as DaemonId | undefined) ?? null}
				host={targetName}
			/>
		</div>
	);
};

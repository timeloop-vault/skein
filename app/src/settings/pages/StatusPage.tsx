// Settings → Status (#1042): a read-only description of the daemon chosen in
// the section list. Reads the target directly (not DaemonPage), so it works
// even when that daemon's settings failed to load.

import { useContext, useEffect, useState } from "react";
import { DaemonTargetContext } from "../daemonTarget.tsx";
import { SettingsCard, SettingsPageHeader, SettingsRow } from "../SettingsRows.tsx";
import {
	agentApiRow,
	daemonArg,
	fetchStatus,
	hostNameRow,
	REFRESH_MS,
	type RowText,
	runningRow,
	type StatusData,
} from "../statusModel.ts";
import "./StatusPage.css";

const help = (r: RowText | undefined): React.ReactNode =>
	r?.error ? <div className="err">{r.error}</div> : undefined;

export const StatusPage = () => {
	const ctx = useContext(DaemonTargetContext);
	if (ctx === null) throw new Error("StatusPage outside DaemonTargetContext");
	const { targetKey, targetName, targetBuild } = ctx;
	const [loaded, setLoaded] = useState<{ key: string; data: StatusData } | undefined>(undefined);

	useEffect(() => {
		let live = true;
		const load = () => {
			void fetchStatus(daemonArg(targetKey)).then((data) => {
				if (live) setLoaded({ key: targetKey, data });
			});
		};
		load();
		const timer = setInterval(load, REFRESH_MS);
		return () => {
			live = false;
			clearInterval(timer);
		};
	}, [targetKey]);

	const data = loaded?.key === targetKey ? loaded.data : undefined;
	const loading = <span className="sk-help">Loading…</span>;
	const host = data && hostNameRow(data.status);
	const api = data && agentApiRow(data.agentApi);
	const running = data && runningRow(data.status);

	return (
		<>
			<SettingsPageHeader
				title="Status"
				host={targetName}
				description="Describes the daemon chosen in the section list."
			/>
			<SettingsCard>
				<SettingsRow
					label="Host name"
					help={help(host)}
					control={host ? <span className="set-mono">{host.value}</span> : loading}
				/>
				<SettingsRow
					label="skeind version"
					control={<span className="set-mono">{targetBuild ?? "—"}</span>}
				/>
				<SettingsRow
					label="Agent API"
					help={help(api)}
					control={
						api ? (
							<span className="set-status-value">
								<span
									className={
										api.up === undefined
											? undefined
											: api.up
												? "set-status-dot up"
												: "set-status-dot"
									}
									aria-hidden="true"
								/>
								{api.value}
							</span>
						) : (
							loading
						)
					}
				/>
				<SettingsRow
					label="Running harnesses"
					help={help(running)}
					control={running ? <span className="set-mono">{running.value}</span> : loading}
				/>
			</SettingsCard>
		</>
	);
};

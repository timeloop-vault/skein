// Settings → About: version, the in-app updater and (until #1042 moves it to
// the Status page) the agent review API status. Tauri's updater plugin
// handles the cryptographic verification (against the pubkey in
// tauri.conf.json) and writes the new bundle in place.

import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { check } from "@tauri-apps/plugin-updater";
import { useCallback, useEffect, useState } from "react";
import { installUpdate, restartApp } from "./exitGuard.ts";
import { SettingsCard, SettingsPageHeader, SettingsRow } from "./settings/SettingsRows.tsx";
import { UpdaterProxyField } from "./UpdaterProxyField.tsx";
import { formatFailure, RELEASES_URL, updaterCheckProxy, updaterDiagnose } from "./updaterProxy.ts";
import "./settings/SettingsControls.css";

type UpdateState =
	| { status: "idle" }
	| { status: "checking" }
	| { status: "current" }
	| { status: "available"; version: string; notes: string | undefined }
	| { status: "downloading"; downloaded: number; total: number | undefined }
	| { status: "installing" }
	| { status: "ready" }
	| { status: "restarting" }
	| { status: "error"; message: string; lines: string[] };

// #692: an install outlives the About panel. Closing Settings must not
// lose the restart, and a fresh check would offer the same version again
// while the old binary is still the one running.
let installedThisSession = false;

/// Mirror of `agent_api::state::AgentApiStatus` (#213).
interface AgentApiStatus {
	/** The bound port, or null when the listener never came up. */
	port: number | null;
	error: string | null;
}

// #614: the plugin can't be hooked globally, so resolve the proxy per check.
// The URL may hold credentials: it is never rendered or logged.
const checkWithProxy = async () => {
	const proxy = await updaterCheckProxy().catch(() => {
		console.warn("[skein] updater_check_proxy failed; checking without it");
		return null;
	});
	return check(proxy ? { proxy } : undefined);
};

export const AboutSettings = () => {
	// Updater UI: pulled into the modal so the user can check + install
	// updates from a discoverable surface. Tauri's updater plugin
	// handles the cryptographic verification (against the pubkey in
	// tauri.conf.json) and writes the new bundle in place.
	const [version, setVersion] = useState<string>("");
	useEffect(() => {
		void getVersion()
			.then(setVersion)
			.catch((err: unknown) => {
				// #505: a failed lookup must not be an unhandled rejection.
				console.warn("[skein] getVersion failed:", err);
				setVersion("unknown");
			});
	}, []);

	// #213: whether the agent-facing review API came up. Shown because
	// the alternative is an agent whose review tools silently do not
	// exist, which looks like a broken harness rather than a bound port
	// that never bound (#176).
	const [agentApi, setAgentApi] = useState<AgentApiStatus | undefined>(undefined);
	useEffect(() => {
		void invoke<AgentApiStatus>("agent_api_status")
			.then(setAgentApi)
			.catch((err: unknown) => {
				setAgentApi({ port: null, error: err instanceof Error ? err.message : String(err) });
			});
	}, []);

	const [update, setUpdate] = useState<UpdateState>(() =>
		installedThisSession ? { status: "ready" } : { status: "idle" },
	);
	// #614: keep the plugin's message, then ask Rust why (cause chain +
	// effective proxy). The diagnosis failing must not hide the real error.
	const failWith = useCallback(async (err: unknown) => {
		const message = err instanceof Error ? err.message : String(err);
		const diagnosis = await updaterDiagnose().catch((e: unknown) => {
			console.warn("[skein] updater_diagnose failed:", e);
			return null;
		});
		setUpdate({ status: "error", message, lines: formatFailure(message, diagnosis) });
	}, []);

	const checkForUpdate = useCallback(async () => {
		setUpdate({ status: "checking" });
		try {
			const found = await checkWithProxy();
			if (!found) {
				setUpdate({ status: "current" });
				return;
			}
			setUpdate({ status: "available", version: found.version, notes: found.body });
		} catch (err: unknown) {
			await failWith(err);
		}
	}, [failWith]);

	const downloadAndInstall = useCallback(async () => {
		setUpdate({ status: "downloading", downloaded: 0, total: undefined });
		try {
			const found = await checkWithProxy();
			if (!found) {
				setUpdate({ status: "current" });
				return;
			}
			let downloaded = 0;
			let total: number | undefined;
			await found.download((event) => {
				if (event.event === "Started") {
					total = event.data.contentLength;
					setUpdate({ status: "downloading", downloaded: 0, total });
				} else if (event.event === "Progress") {
					downloaded += event.data.chunkLength;
					setUpdate({ status: "downloading", downloaded, total });
				}
			});
			// #698: the guard runs after the download so its prompt covers
			// edits made meanwhile; the install may end the app.
			setUpdate({ status: "installing" });
			const back = { status: "available", version: found.version, notes: found.body } as const;
			// A failing install is an updater error; a failing guard is not.
			let installError: { err: unknown } | undefined;
			let installed = false;
			try {
				installed = await installUpdate({
					install: () =>
						found.install().catch((err: unknown) => {
							installError = { err };
							throw err;
						}),
				});
			} catch (err: unknown) {
				if (installError) throw installError.err;
				console.error("[skein] install guard failed:", err);
			}
			if (!installed) {
				setUpdate(back);
				return;
			}
			// Only now is the bundle replaced: restarting any earlier could
			// relaunch a half-written one.
			installedThisSession = true;
			setUpdate({ status: "ready" });
		} catch (err: unknown) {
			await failWith(err);
		}
	}, [failWith]);

	const restart = useCallback(async () => {
		setUpdate({ status: "restarting" });
		try {
			if (!(await restartApp())) setUpdate({ status: "ready" });
		} catch (err: unknown) {
			console.error("[skein] restart failed:", err);
			setUpdate({ status: "ready" });
		}
	}, []);

	// Nothing to check while an update is in flight or waiting on the restart.
	const busy = ["checking", "downloading", "installing", "ready", "restarting"].includes(
		update.status,
	);

	// The result of the last check or install is the Version row's help line;
	// with none, the help is the version itself.
	const result =
		update.status === "idle" || update.status === "checking" ? undefined : (
			<>
				{update.status === "current" && <span>You're on the latest version.</span>}
				{update.status === "available" && (
					<>
						<span>
							Update available: <strong>{update.version}</strong>
						</span>
						{update.notes && <pre className="set-status-notes">{update.notes}</pre>}
					</>
				)}
				{update.status === "downloading" && (
					<span>
						Downloading…{" "}
						{update.total
							? `${Math.round((update.downloaded / update.total) * 100)}%`
							: `${(update.downloaded / 1024).toFixed(0)} KB`}
					</span>
				)}
				{update.status === "installing" && <span>Installing…</span>}
				{(update.status === "ready" || update.status === "restarting") && (
					<span>Update installed. Restart Skein to use the new version.</span>
				)}
				{update.status === "error" &&
					update.lines.map((line) => (
						<div key={line} className="err">
							{line}
						</div>
					))}
			</>
		);

	return (
		<>
			<SettingsPageHeader title="About" description="Version and updates." />
			<SettingsCard>
				<SettingsRow
					label="Version"
					help={result ?? <span className="set-mono">Skein {version || "—"}</span>}
					control={
						<>
							{update.status === "available" && (
								<button type="button" className="sk-btn primary" onClick={downloadAndInstall}>
									Download & install
								</button>
							)}
							{(update.status === "ready" || update.status === "restarting") && (
								<button
									type="button"
									className="sk-btn primary"
									onClick={restart}
									disabled={update.status === "restarting"}
								>
									{update.status === "restarting" ? "Restarting…" : "Restart now"}
								</button>
							)}
							{update.status === "error" && (
								<button type="button" className="sk-btn" onClick={() => void openUrl(RELEASES_URL)}>
									Download manually
								</button>
							)}
							<button type="button" className="sk-btn" onClick={checkForUpdate} disabled={busy}>
								{update.status === "checking" ? "Checking…" : "Check for updates"}
							</button>
						</>
					}
				/>
				<UpdaterProxyField />
				{/* Temporary: #1042 moves the agent API status to the Status page. */}
				{agentApi && (
					<SettingsRow
						label="Agent API"
						help={
							agentApi.port != null ? (
								"Review tools for agents in this session."
							) : (
								<>
									<div className="err">{agentApi.error ?? "unknown reason"}</div>
									<div>Review tools for agents in this session.</div>
								</>
							)
						}
						control={<span>{agentApi.port != null ? "Running" : "Down"}</span>}
					/>
				)}
			</SettingsCard>
		</>
	);
};

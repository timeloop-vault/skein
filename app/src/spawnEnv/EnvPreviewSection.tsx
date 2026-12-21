import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import type { EnvPreview } from "../types.ts";
import { DROP_REASON, PROBE_TONE, SOURCE_LABEL } from "./constants.ts";
import "../SpawnEnvPanel.css";
import { LoginEnvKeys } from "./LoginEnvKeys.tsx";

export function profilePreviewLine(preview: EnvPreview): string {
	if (!preview.envProfile) return "No env profile active";
	const parts: string[] = [];
	const set = preview.profileSetKeys ?? [];
	const unset = preview.profileUnsetKeys ?? [];
	if (set.length > 0) parts.push(`sets ${set.join(", ")}`);
	if (unset.length > 0) parts.push(`unsets ${unset.join(", ")}`);
	return `Profile "${preview.envProfile}": ${parts.length > 0 ? parts.join(" · ") : "no variables"}`;
}

/** The read-only "Preview" card: probe status, the resolved PATH and
 *  the warnings the backend raised about the current settings. */
export const EnvPreviewSection = ({
	preview,
	busy,
	onReprobe,
}: {
	preview: EnvPreview | null;
	busy: boolean;
	onReprobe: () => void;
}) => {
	const probeTone = preview ? (PROBE_TONE[preview.probe.state] ?? "muted") : "muted";
	const missingPrograms = preview?.programs.filter((p) => p.resolved === null) ?? [];
	return (
		<SettingsCard heading="Preview">
			<SettingsRow
				label={
					<span className="set-mono">
						PATH = … ({preview ? `${preview.path.length} entries` : "reading"})
					</span>
				}
				help="The environment a new harness will get."
				control={
					<button type="button" className="sk-btn" onClick={() => void onReprobe()} disabled={busy}>
						Re-probe
					</button>
				}
			/>
			<div className="set-env-block">
				<div className="set-env-status">
					<span className={`sk-env-dot sk-env-${probeTone}`} />
					<span className="sk-env-status-text">
						{preview
							? {
									captured: `PATH captured from ${preview.probe.shell} in ${preview.probe.elapsedMs} ms`,
									pending: "Asking your shell…",
									disabled: "PATH capture is turned off",
									not_applicable: "Using the live Windows registry PATH",
									unsupported_shell: "No PATH capture for this shell",
									timeout: "Your shell did not answer in time",
									spawn_failed: "Could not start your shell",
									no_payload: "Your shell answered with nothing usable",
								}[preview.probe.state]
							: "Reading…"}
					</span>
					<span className="sk-env-launch">
						launched from {preview?.launchContext === "terminal" ? "a terminal" : "the desktop"}
					</span>
				</div>

				{preview && <div className="sk-help">{profilePreviewLine(preview)}</div>}

				{preview?.probe.message && <div className="sk-help">{preview.probe.message}</div>}

				{missingPrograms.length > 0 && (
					<div className="sk-env-banner sk-env-warn">
						Not on this PATH: {missingPrograms.map((p) => p.name).join(", ")}. A harness for one of
						these would fail to start.
					</div>
				)}

				<div className="sk-env-path">
					{preview?.path.map((row) => (
						<div
							className={`sk-env-path-row${row.exists ? "" : " sk-env-missing"}`}
							key={row.entry}
						>
							<span className={`sk-env-badge sk-env-badge-${row.source}`}>
								{SOURCE_LABEL[row.source] ?? row.source}
							</span>
							<span className="sk-env-path-entry">{row.entry}</span>
							{!row.exists && <span className="sk-env-note">missing</span>}
						</div>
					))}
				</div>
				<div className="sk-env-programs">
					{preview?.programs.map((p) => (
						<div className="sk-env-program" key={p.name}>
							<span className="sk-env-program-name">{p.name}</span>
							<span className={p.resolved ? "sk-env-program-ok" : "sk-env-program-missing"}>
								{p.resolved ?? "not found"}
							</span>
						</div>
					))}
				</div>

				{preview?.probe.state === "captured" && preview.probe.envCaptured && (
					<LoginEnvKeys keys={preview.loginEnvKeys} />
				)}

				{preview && preview.droppedAdditions.length > 0 && (
					<div className="sk-env-banner sk-env-warn">
						Skipped:{" "}
						{preview.droppedAdditions
							.map((d) => `${d.entry} (${DROP_REASON[d.reason] ?? d.reason})`)
							.join(", ")}
					</div>
				)}

				{preview?.shellRejected && (
					<div className="sk-env-banner sk-env-warn">
						<code>{preview.shellRejected}</code> isn't a runnable file, so it's being ignored —
						Skein is using <code>{preview.shell}</code>.
					</div>
				)}

				{preview && preview.ignoredEnvKeys.length > 0 && (
					<div className="sk-env-banner sk-env-warn">
						Skein sets these itself, so your values are ignored: {preview.ignoredEnvKeys.join(", ")}
						. Use “Additional PATH directories” to change PATH.
					</div>
				)}
			</div>
		</SettingsCard>
	);
};

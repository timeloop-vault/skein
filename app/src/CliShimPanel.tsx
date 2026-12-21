// Settings → Command line (epic #255): install the `skein` command, so
// `skein .` in a terminal opens that folder in Skein — VS Code's
// "Install 'code' command in PATH", because a macOS .app's binary is
// never on PATH itself. The script and every decision about it live in
// `cli_shim.rs`; this panel only reports its status and asks for the
// three actions. The command is named per build profile (`skein`,
// `skein-local`, `skein-dev`), so installing one never shadows another.
// On Windows (#397) Install also adds the folder to the user PATH, and
// terminals already open keep their old PATH; the status says which
// platform it is, so nothing here guesses from the path.

import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import "./CliShimPanel.css";

/** Mirror of `cli_shim::CliShimStatus`. */
interface CliShimStatus {
	command: string;
	path: string;
	dir: string;
	windows: boolean;
	state: "installed" | "absent" | "foreign";
	stale: boolean;
	onPath: boolean | null;
	unsupported: string | null;
}

const errorText = (err: unknown) => (err instanceof Error ? err.message : String(err));

export const CliShimPanel = () => {
	const [status, setStatus] = useState<CliShimStatus | undefined>(undefined);
	const [error, setError] = useState<string | null>(null);
	const [busy, setBusy] = useState(false);

	useEffect(() => {
		void invoke<CliShimStatus>("cli_shim_status")
			.then(setStatus)
			.catch((err: unknown) => setError(errorText(err)));
	}, []);

	const run = useCallback(async (command: "cli_shim_install" | "cli_shim_uninstall") => {
		setBusy(true);
		setError(null);
		try {
			setStatus(await invoke<CliShimStatus>(command));
		} catch (err: unknown) {
			setError(errorText(err));
		} finally {
			setBusy(false);
		}
	}, []);

	if (!status) {
		return error ? (
			<SettingsCard heading="The skein command">
				<SettingsRow label="Could not read the command's status" help={error} control={null} />
			</SettingsCard>
		) : null;
	}

	const { dir, command } = status;
	const installed = status.state === "installed";
	const install = () => void run("cli_shim_install");

	if (status.unsupported) {
		return (
			<SettingsCard heading="The skein command">
				<SettingsRow label="Not available here" help={status.unsupported} control={null} />
			</SettingsCard>
		);
	}

	let label: ReactNode;
	if (installed) {
		label = (
			<>
				The <code>{command}</code> command is installed
			</>
		);
	} else if (status.state === "foreign") {
		label = (
			<>
				A file named <code>{command}</code> is already there
			</>
		);
	} else {
		label = (
			<>
				The <code>{command}</code> command is not installed
			</>
		);
	}

	const help = (
		<>
			Running <code>{command} .</code> in a folder opens it as a room, or focuses the room that
			already owns it.
			{installed && (
				<span className="cli-note">
					Installed at <code>{status.path}</code>
				</span>
			)}
			{status.state === "foreign" && (
				<span className="cli-note">
					<code>{status.path}</code> exists but wasn't installed by Skein, so it's left alone.
				</span>
			)}
			{installed && status.stale && (
				<span className="cli-note">
					It points at a different copy of Skein than this one. Update rewrites it.
				</span>
			)}
			{installed && status.onPath === false && !status.windows && (
				<span className="cli-note err">
					<code>{dir}</code> isn't on your shell's PATH, so the command won't be found. Add{" "}
					<code>export PATH="$HOME/.local/bin:$PATH"</code> to your shell profile.
				</span>
			)}
			{installed && status.onPath === false && status.windows && (
				<span className="cli-note err">
					<code>{dir}</code> isn't on your user PATH, so the command won't be found.
				</span>
			)}
			{installed && status.onPath === true && status.windows && (
				<span className="cli-note">
					Terminals opened before the install keep their old PATH, so open a new terminal window to
					use <code>{command}</code>.
				</span>
			)}
			{error && <span className="cli-note err">{error}</span>}
		</>
	);

	const control = (
		<>
			{status.state === "absent" && (
				<button type="button" className="sk-btn" disabled={busy} onClick={install}>
					Install
				</button>
			)}
			{installed && status.stale && (
				<button type="button" className="sk-btn" disabled={busy} onClick={install}>
					Update
				</button>
			)}
			{installed && status.onPath === false && status.windows && (
				<button type="button" className="sk-btn" disabled={busy} onClick={install}>
					Add to PATH
				</button>
			)}
			{installed && (
				<button
					type="button"
					className="sk-btn ghost"
					disabled={busy}
					onClick={() => void run("cli_shim_uninstall")}
				>
					Remove
				</button>
			)}
		</>
	);

	return (
		<SettingsCard heading="The skein command">
			<SettingsRow label={label} help={help} control={control} />
		</SettingsCard>
	);
};

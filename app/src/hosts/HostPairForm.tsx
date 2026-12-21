// The "Add host" / "Pair again" form (#987, #1038): the pairing steps as a
// numbered list, then the shared Settings rows for what the user types in.

import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useEffect, useId, useRef, useState } from "react";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import "../settings/SettingsControls.css";
import { hostErrorText } from "./hostErrorText.ts";
import { canSubmitPair, keepsPairingString, validatePort } from "./hostsModel.ts";
import { pairCommand } from "./pairCommand.ts";
import type { HostView, PairArgs } from "./types.ts";
import { isHostError } from "./types.ts";
import "./HostPairForm.css";

export interface PairPrefill {
	address: string;
	port: number;
	deviceName: string;
}

export const HostPairForm = ({
	prefill,
	onPair,
	onCancel,
}: {
	prefill: PairPrefill | null;
	onPair: (args: PairArgs) => Promise<HostView>;
	onCancel: () => void;
}) => {
	const [address, setAddress] = useState(prefill?.address ?? "");
	const [port, setPort] = useState(prefill ? String(prefill.port) : "");
	const [pairingString, setPairingString] = useState("");
	const [deviceName, setDeviceName] = useState(prefill?.deviceName ?? "");
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const [copied, setCopied] = useState(false);
	const copiedTimer = useRef<number | undefined>(undefined);
	const ids = { name: useId(), address: useId(), port: useId(), code: useId() };

	useEffect(() => () => window.clearTimeout(copiedTimer.current), []);

	const form = { address, port, pairingString, deviceName };
	const parsed = validatePort(port);
	const command = pairCommand(deviceName);
	const named = deviceName.trim() !== "";

	const copy = (): void => {
		void writeText(command)
			.then(() => {
				setCopied(true);
				window.clearTimeout(copiedTimer.current);
				copiedTimer.current = window.setTimeout(() => setCopied(false), 1500);
			})
			.catch(() => {});
	};

	const submit = async (): Promise<void> => {
		if (busy || !canSubmitPair(form) || !("port" in parsed)) return;
		setBusy(true);
		setError(null);
		try {
			await onPair({
				address: address.trim(),
				port: parsed.port,
				pairingString: pairingString.trim(),
				deviceName: deviceName.trim(),
			});
			setPairingString("");
			onCancel();
		} catch (e) {
			setError(hostErrorText(e));
			// The code is single-use: any attempt that got as far as sending it
			// may have burned it. A non-host error clears it too.
			if (!isHostError(e) || !keepsPairingString(e.code)) setPairingString("");
			setBusy(false);
		}
	};

	return (
		<form
			onSubmit={(e) => {
				e.preventDefault();
				void submit();
			}}
		>
			<SettingsCard heading="Add a host">
				<ol className="sk-pair-steps">
					<li>Log in to the host, for example over ssh.</li>
					<li>
						Name this device, then run this there:
						<div className="sk-pair-name">
							<label className="sk-pair-name-label" htmlFor={ids.name}>
								Device name
							</label>
							<input
								id={ids.name}
								className="set-text-input"
								placeholder="Name for this device"
								value={deviceName}
								disabled={busy}
								onChange={(e) => setDeviceName(e.target.value)}
								autoComplete="off"
								spellCheck={false}
							/>
						</div>
						<div className="sk-pair-command">
							<code>{command}</code>
							<button
								type="button"
								className="sk-btn"
								disabled={!named}
								onClick={copy}
								aria-label="Copy the command"
							>
								{copied ? "Copied" : "Copy"}
							</button>
						</div>
						<div className="sk-pair-help">
							If skeind is not found, run <code>~/.local/share/skeind/skeind</code> instead.
						</div>
					</li>
					<li>
						Paste the string it prints (it starts with <code>skeinpair1.</code>) below, with the
						host's address and port.
					</li>
				</ol>
				<SettingsRow
					label="Address"
					htmlFor={ids.address}
					wide
					control={
						<input
							id={ids.address}
							className="set-text-input"
							placeholder="host name or IP"
							value={address}
							disabled={busy}
							onChange={(e) => setAddress(e.target.value)}
							autoComplete="off"
							spellCheck={false}
						/>
					}
				/>
				<SettingsRow
					label="Port"
					htmlFor={ids.port}
					wide
					control={
						<input
							id={ids.port}
							className="set-text-input"
							inputMode="numeric"
							value={port}
							disabled={busy}
							onChange={(e) => setPort(e.target.value)}
							autoComplete="off"
							spellCheck={false}
						/>
					}
				/>
				<SettingsRow
					label="Pairing string"
					help="The code works once and expires after five minutes."
					htmlFor={ids.code}
					wide
					control={
						<input
							id={ids.code}
							className="set-text-input sk-pair-mono"
							placeholder="skeinpair1.…"
							value={pairingString}
							disabled={busy}
							onChange={(e) => setPairingString(e.target.value)}
							autoComplete="off"
							autoCorrect="off"
							autoCapitalize="off"
							spellCheck={false}
						/>
					}
				/>
				{error !== null && (
					<div className="sk-pair-error" role="alert">
						{error}
					</div>
				)}
				<div className="sk-pair-actions">
					<button type="submit" className="sk-btn primary" disabled={busy || !canSubmitPair(form)}>
						{busy ? "Pairing…" : "Pair"}
					</button>
					<button type="button" className="sk-btn ghost" disabled={busy} onClick={onCancel}>
						Cancel
					</button>
				</div>
			</SettingsCard>
		</form>
	);
};

// The "Add host" / "Pair again" form (#987, #1038): one card of shared Settings
// rows, with the numbered pairing steps between the fields.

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
			className="sk-pair-form"
			onSubmit={(e) => {
				e.preventDefault();
				void submit();
			}}
		>
			<SettingsCard heading="Add a host">
				<SettingsRow
					label={
						<span className="sk-pair-step">
							<span className="sk-pair-num">1</span>
							<span>Log in to the host, for example over ssh.</span>
						</span>
					}
					control={null}
				/>
				<SettingsRow
					label={
						<span className="sk-pair-step">
							<span className="sk-pair-num">2</span>
							<span>Name this device, then run this there:</span>
						</span>
					}
					control={null}
				/>
				<SettingsRow
					label="Device name"
					htmlFor={ids.name}
					control={
						<input
							id={ids.name}
							className="set-text-input set-mono"
							placeholder="Name for this device"
							value={deviceName}
							disabled={busy}
							onChange={(e) => setDeviceName(e.target.value)}
							autoComplete="off"
							spellCheck={false}
						/>
					}
				/>
				<SettingsRow
					label={<code className="sk-pair-command">{command}</code>}
					help={
						<>
							If skeind is not found, run <code>~/.local/share/skeind/skeind</code> instead.
						</>
					}
					control={
						<button
							type="button"
							className="sk-btn"
							disabled={!named}
							onClick={copy}
							aria-label="Copy the command"
						>
							{copied ? "Copied" : "Copy"}
						</button>
					}
				/>
				<SettingsRow
					label={
						<span className="sk-pair-step">
							<span className="sk-pair-num">3</span>
							<span>
								Paste the string it prints (it starts with <code>skeinpair1.</code>) below, with the
								host's address and port.
							</span>
						</span>
					}
					control={null}
				/>
				<SettingsRow
					label="Address"
					htmlFor={ids.address}
					control={
						<input
							id={ids.address}
							className="set-text-input set-mono"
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
					control={
						<input
							id={ids.port}
							className="set-text-input set-mono"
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
					control={
						<input
							id={ids.code}
							className="set-text-input set-mono"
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

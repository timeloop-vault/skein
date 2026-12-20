// The "Add host" / "Pair again" form (#987).

import { useState } from "react";
import { hostErrorText } from "./hostErrorText.ts";
import { canSubmitPair, keepsPairingString, validatePort } from "./hostsModel.ts";
import type { HostView, PairArgs } from "./types.ts";
import { isHostError } from "./types.ts";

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

	const form = { address, port, pairingString, deviceName };
	const parsed = validatePort(port);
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
			className="sk-hosts-form"
			onSubmit={(e) => {
				e.preventDefault();
				void submit();
			}}
		>
			<div className="sk-hosts-row">
				<input
					className="sk-input sk-hosts-address"
					placeholder="Address (host name or IP)"
					aria-label="Address"
					value={address}
					disabled={busy}
					onChange={(e) => setAddress(e.target.value)}
					autoComplete="off"
					spellCheck={false}
				/>
				<input
					className="sk-input sk-hosts-port"
					placeholder="Port"
					aria-label="Port"
					inputMode="numeric"
					value={port}
					disabled={busy}
					onChange={(e) => setPort(e.target.value)}
					autoComplete="off"
					spellCheck={false}
				/>
			</div>
			<input
				className="sk-input"
				placeholder="Pairing string (skeinpair1.…)"
				aria-label="Pairing string"
				value={pairingString}
				disabled={busy}
				onChange={(e) => setPairingString(e.target.value)}
				autoComplete="off"
				autoCorrect="off"
				autoCapitalize="off"
				spellCheck={false}
			/>
			<div className="sk-help">
				On the host, run <code>skeind pair</code> and paste what it prints. The code works once and
				expires after a few minutes.
			</div>
			<input
				className="sk-input"
				placeholder="Name for this device"
				aria-label="Device name"
				value={deviceName}
				disabled={busy}
				onChange={(e) => setDeviceName(e.target.value)}
				autoComplete="off"
				spellCheck={false}
			/>
			{error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
			)}
			<div className="sk-hosts-actions">
				<button type="submit" className="sk-btn primary" disabled={busy || !canSubmitPair(form)}>
					{busy ? "Pairing…" : "Pair"}
				</button>
				<button type="button" className="sk-btn ghost" disabled={busy} onClick={onCancel}>
					Cancel
				</button>
			</div>
		</form>
	);
};

// One host in Settings > Hosts (#987).

import { useState } from "react";
import { showDevices } from "./devicesModel.ts";
import { HostDevices } from "./HostDevices.tsx";
import { hostErrorText } from "./hostErrorText.ts";
import { hostStatus } from "./hostsModel.ts";
import type { HostView } from "./types.ts";

export const HostRow = ({
	host,
	onSetEnabled,
	onRemove,
	onRetry,
	onRepair,
}: {
	host: HostView;
	onSetEnabled: (daemonId: string, enabled: boolean) => Promise<void>;
	onRemove: (daemonId: string) => Promise<void>;
	onRetry: (daemonId: string) => Promise<void>;
	onRepair: (host: HostView) => void;
}) => {
	const [confirming, setConfirming] = useState(false);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const status = hostStatus(host);

	const run = async (f: () => Promise<void>): Promise<void> => {
		if (busy) return;
		setBusy(true);
		setError(null);
		try {
			await f();
		} catch (e) {
			setError(hostErrorText(e));
		} finally {
			setBusy(false);
			setConfirming(false);
		}
	};

	return (
		<div className="sk-host">
			<div className="sk-host-main">
				<span className={`sk-host-dot ${status.tone}`} aria-hidden="true" />
				<div className="sk-host-id">
					<span className="sk-host-name">{host.name}</span>
					<span className="sk-host-addr">
						{host.address}:{host.port}
					</span>
				</div>
				<span className="sk-host-status">{status.label}</span>
				<label className="sk-host-enable">
					<input
						type="checkbox"
						checked={host.enabled}
						disabled={busy}
						onChange={(e) => void run(() => onSetEnabled(host.daemonId, e.target.checked))}
					/>
					Enabled
				</label>
			</div>
			{status.detail !== undefined && <div className="sk-help">{status.detail}</div>}
			{error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
			)}
			{showDevices(host) && <HostDevices daemonId={host.daemonId} />}
			<div className="sk-hosts-actions">
				{status.action === "retry" && (
					<button
						type="button"
						className="sk-btn"
						disabled={busy}
						onClick={() => void run(() => onRetry(host.daemonId))}
					>
						Retry
					</button>
				)}
				{status.action === "repair" && (
					<button type="button" className="sk-btn" disabled={busy} onClick={() => onRepair(host)}>
						Pair again
					</button>
				)}
				{confirming ? (
					<>
						<span className="sk-help">Remove this host and its keychain token?</span>
						<button
							type="button"
							className="sk-btn primary"
							disabled={busy}
							onClick={() => void run(() => onRemove(host.daemonId))}
						>
							Remove
						</button>
						<button type="button" className="sk-btn ghost" onClick={() => setConfirming(false)}>
							Keep
						</button>
					</>
				) : (
					<button
						type="button"
						className="sk-btn ghost"
						disabled={busy}
						onClick={() => setConfirming(true)}
					>
						Remove
					</button>
				)}
			</div>
		</div>
	);
};

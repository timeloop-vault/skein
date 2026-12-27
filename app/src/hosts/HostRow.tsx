// One host in Settings > Hosts (#987): a Settings card, heading = name, state at the right.

import { useRef, useState, useSyncExternalStore } from "react";
import { daemonStateStore } from "../daemonStateMirror.ts";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { SettingsSwitch } from "../settings/SettingsSwitch.tsx";
import { peerLinksStore } from "./appPeerLinksStore.ts";
import { showDevices } from "./devicesModel.ts";
import { HostDevices } from "./HostDevices.tsx";
import { HostLink } from "./HostLink.tsx";
import { hostErrorText } from "./hostErrorText.ts";
import { hostStatus } from "./hostsModel.ts";
import { buildOf, hostVersionRow } from "./hostVersion.ts";
import { linkInputFor, removeConfirmText } from "./linkModel.ts";
import type { HostView } from "./types.ts";
import { useCopy } from "./useCopy.ts";
import "./HostPairForm.css";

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
	// `busy` is stale until the next render; two clicks can land before it.
	const running = useRef(false);
	const [error, setError] = useState<string | null>(null);
	const [devicesOpen, setDevicesOpen] = useState(false);
	const status = hostStatus(host);
	const local = useSyncExternalStore(daemonStateStore.subscribe, daemonStateStore.getSnapshot);
	const version = hostVersionRow(host, buildOf(local.state));
	const { copied, copy } = useCopy();
	const links = useSyncExternalStore(peerLinksStore.subscribe, peerLinksStore.getSnapshot);
	const linked = linkInputFor(host, links).localEntry !== undefined;
	const devices = showDevices(host);
	// Collapse when devices stop being shown, so the list does not reopen by itself.
	if (!devices && devicesOpen) setDevicesOpen(false);
	const switchId = `host-enabled-${host.daemonId}`;

	const run = async (f: () => Promise<void>): Promise<void> => {
		if (running.current) return;
		running.current = true;
		setBusy(true);
		setError(null);
		try {
			await f();
		} catch (e) {
			setError(hostErrorText(e));
		} finally {
			running.current = false;
			setBusy(false);
			setConfirming(false);
		}
	};

	const removal = removeConfirmText(host, linked, links.localId);

	const heading = (
		<span className="sk-host-heading">
			<span className="sk-host-name">{host.name}</span>
			<span className="sk-host-addr">
				{host.address}:{host.port}
			</span>
		</span>
	);

	const state = (
		<span className="sk-host-state">
			<span className={`sk-host-dot ${status.tone}`} aria-hidden="true" />
			{status.label}
		</span>
	);

	const buttons = (
		<>
			{devices && (
				<button
					type="button"
					className="sk-btn"
					aria-expanded={devicesOpen}
					onClick={() => setDevicesOpen(!devicesOpen)}
				>
					Devices
				</button>
			)}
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
					<span className="sk-confirm-question">
						{removal.before}
						{removal.command !== null && <code className="set-mono">{removal.command}</code>}
						{removal.after}
					</span>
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
					className="sk-btn"
					disabled={busy}
					onClick={() => setConfirming(true)}
				>
					Remove
				</button>
			)}
		</>
	);

	return (
		<SettingsCard heading={heading} headingControl={state}>
			<SettingsRow
				label="Connect to this host"
				help="When off, its rooms are hidden and Skein does not connect."
				switchId={switchId}
				control={
					<SettingsSwitch
						id={switchId}
						checked={host.enabled}
						disabled={busy}
						onChange={(on) => void run(() => onSetEnabled(host.daemonId, on))}
					/>
				}
			/>
			{version && (
				<SettingsRow
					label="skeind version"
					help={
						version.notice && (
							<>
								{version.notice}
								{version.command && (
									<span className="sk-host-command">
										<code className="sk-pair-command">{version.command}</code>
										<button
											type="button"
											className="sk-btn"
											onClick={() => copy(version.command ?? "")}
											aria-label="Copy the command"
										>
											{copied ? "Copied" : "Copy"}
										</button>
									</span>
								)}
							</>
						)
					}
					control={<span className="set-mono">{version.version}</span>}
				/>
			)}
			<HostLink host={host} busy={busy} run={run} />
			<SettingsRow
				label="Connection"
				help={status.detail}
				labelId={`host-connection-${host.daemonId}`}
				control={
					<div
						className="sk-hosts-actions"
						role="group"
						aria-labelledby={`host-connection-${host.daemonId}`}
					>
						{buttons}
					</div>
				}
			/>
			{error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
			)}
			{devices && devicesOpen && <HostDevices daemonId={host.daemonId} />}
		</SettingsCard>
	);
};

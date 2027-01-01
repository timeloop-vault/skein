// The devices list of one daemon, with revoke (#988, design D11): a connected
// host on Settings > Hosts, this computer on Settings > This computer (#1210).

import { useCallback, useEffect, useRef, useState } from "react";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { devicesList, devicesRevoke } from "./api.ts";
import {
	deviceRowText,
	revokeConfirmText,
	revokeRejectionExpected,
	sortDevices,
} from "./devicesModel.ts";
import { hostErrorText } from "./hostErrorText.ts";
import type { DeviceEntry } from "./types.ts";
import "./SettingsHosts.css";

export const HostDevices = ({
	daemonId,
	reload,
	emptyText,
	heading,
}: {
	daemonId: string;
	/** A change reads the list again; the rows and an open confirm stay. */
	reload?: string;
	emptyText?: string;
	/** Draws the list as a card of its own, with Refresh in the heading. */
	heading?: string;
}) => {
	// Mounted only while shown: loads on mount.
	const [devices, setDevices] = useState<DeviceEntry[] | null>(null);
	const [loading, setLoading] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const [confirmId, setConfirmId] = useState<string | null>(null);
	const [busy, setBusy] = useState(false);

	const alive = useRef(true);
	const seq = useRef(0);
	useEffect(() => {
		alive.current = true;
		return () => {
			alive.current = false;
		};
	}, []);

	const load = useCallback(
		async (quiet = false): Promise<void> => {
			const mine = ++seq.current;
			const current = () => alive.current && seq.current === mine;
			if (!quiet) {
				setLoading(true);
				setError(null);
			}
			try {
				const list = (await devicesList(daemonId)).devices;
				if (current()) {
					setDevices(list);
					setError(null);
				}
			} catch (e) {
				if (current()) setError(hostErrorText(e));
			} finally {
				if (current()) setLoading(false);
			}
		},
		[daemonId],
	);

	useEffect(() => {
		void load();
	}, [load]);

	const seen = useRef(reload);
	useEffect(() => {
		if (seen.current === reload) return;
		seen.current = reload;
		void load(true);
	}, [reload, load]);

	const revoke = async (d: DeviceEntry): Promise<void> => {
		setBusy(true);
		setError(null);
		let failed = false;
		try {
			await devicesRevoke(daemonId, d.id);
		} catch (e) {
			failed = true;
			if (alive.current && !revokeRejectionExpected(d)) {
				setError(hostErrorText(e));
			}
		}
		if (!alive.current) return;
		setBusy(false);
		setConfirmId(null);
		// Revoking this device drops the host to a refused state, and the
		// rejection (or the unmount) is expected: no error text, no reload.
		if (failed || revokeRejectionExpected(d)) return;
		await load();
	};

	const now = Date.now();
	const refresh = (
		<button
			type="button"
			className={heading === undefined ? "sk-btn" : "sk-btn sk-devices-refresh"}
			disabled={loading}
			onClick={() => void load()}
		>
			Refresh
		</button>
	);
	const list = (
		<div className="sk-host-devices">
			{heading === undefined && <div className="sk-devices-bar">{refresh}</div>}
			{loading && devices === null && (
				<div className="sk-help sk-devices-loading">Loading devices...</div>
			)}
			{error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
			)}
			{devices?.length === 0 && emptyText !== undefined && (
				<div className="sk-help sk-devices-loading">{emptyText}</div>
			)}
			{devices !== null &&
				sortDevices(devices).map((d) => {
					const t = deviceRowText(d, now);
					return (
						<SettingsRow
							key={d.id}
							label={
								<>
									<span className="sk-host-name">{t.name}</span>
									{t.own && <span className="sk-device-own">this device</span>}
								</>
							}
							help={[t.kind, t.created, t.lastUsed, t.expiry, t.revoked, t.connections]
								.filter((x) => x !== undefined)
								.join(" · ")}
							control={
								t.canRevoke &&
								(confirmId === d.id ? (
									<div className="sk-hosts-actions">
										<span className="sk-help">{revokeConfirmText(d)}</span>
										<button
											type="button"
											className="sk-btn primary"
											disabled={busy}
											onClick={() => void revoke(d)}
											aria-label={`Revoke ${t.name}`}
										>
											Revoke
										</button>
										<button
											type="button"
											className="sk-btn ghost"
											onClick={() => setConfirmId(null)}
											aria-label={`Keep ${t.name}`}
										>
											Keep
										</button>
									</div>
								) : (
									<button
										type="button"
										className="sk-btn"
										disabled={busy}
										onClick={() => setConfirmId(d.id)}
										aria-label={`Revoke ${t.name}`}
									>
										Revoke
									</button>
								))
							}
						/>
					);
				})}
		</div>
	);
	if (heading === undefined) return list;
	return (
		<SettingsCard heading={heading} headingControl={refresh}>
			{list}
		</SettingsCard>
	);
};

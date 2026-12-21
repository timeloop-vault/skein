// The devices list of one connected host, with revoke (#988, design D11).

import { useCallback, useEffect, useRef, useState } from "react";
import { SettingsRow } from "../settings/SettingsRows.tsx";
import { devicesList, devicesRevoke } from "./api.ts";
import {
	deviceRowText,
	revokeConfirmText,
	revokeRejectionExpected,
	sortDevices,
} from "./devicesModel.ts";
import { hostErrorText } from "./hostErrorText.ts";
import type { DeviceEntry } from "./types.ts";

export const HostDevices = ({ daemonId }: { daemonId: string }) => {
	// Mounted by HostRow only while its Devices button is on: loads on mount.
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

	const load = useCallback(async (): Promise<void> => {
		const mine = ++seq.current;
		const current = () => alive.current && seq.current === mine;
		setLoading(true);
		setError(null);
		try {
			const list = (await devicesList(daemonId)).devices;
			if (current()) setDevices(list);
		} catch (e) {
			if (current()) setError(hostErrorText(e));
		} finally {
			if (current()) setLoading(false);
		}
	}, [daemonId]);

	useEffect(() => {
		void load();
	}, [load]);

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
	return (
		<div className="sk-host-devices">
			<div className="sk-devices-bar">
				<button type="button" className="sk-btn" disabled={loading} onClick={() => void load()}>
					Refresh
				</button>
			</div>
			{loading && devices === null && (
				<div className="sk-help sk-devices-loading">Loading devices...</div>
			)}
			{error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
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
							help={[t.created, t.lastUsed, t.expiry, t.revoked, t.connections]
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
};

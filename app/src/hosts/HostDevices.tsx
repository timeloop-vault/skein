// The devices list of one connected host, with revoke (#988, design D11).

import { useCallback, useEffect, useRef, useState } from "react";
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
	const [open, setOpen] = useState(false);
	const [devices, setDevices] = useState<DeviceEntry[] | null>(null);
	const [loading, setLoading] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const [confirmId, setConfirmId] = useState<string | null>(null);
	const [busy, setBusy] = useState(false);

	const alive = useRef(true);
	const seq = useRef(0);
	const openRef = useRef(false);
	openRef.current = open;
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
		if (open) {
			void load();
			return;
		}
		// Collapsed: drop the list so re-expanding shows "Loading", and ignore
		// any request still in flight.
		seq.current++;
		setDevices(null);
		setError(null);
		setLoading(false);
	}, [open, load]);

	const revoke = async (d: DeviceEntry): Promise<void> => {
		setBusy(true);
		setError(null);
		let failed = false;
		try {
			await devicesRevoke(daemonId, d.id);
		} catch (e) {
			failed = true;
			if (alive.current && openRef.current && !revokeRejectionExpected(d)) {
				setError(hostErrorText(e));
			}
		}
		if (!alive.current) return;
		setBusy(false);
		setConfirmId(null);
		// Revoking this device drops the host to a refused state, and the
		// rejection (or the unmount) is expected: no error text, no reload.
		// A section collapsed meanwhile stays cleared: no reload either.
		if (failed || revokeRejectionExpected(d) || !openRef.current) return;
		await load();
	};

	const now = Date.now();
	return (
		<div className="sk-host-devices">
			<div className="sk-hosts-actions">
				<button
					type="button"
					className="sk-btn ghost"
					aria-expanded={open}
					onClick={() => setOpen(!open)}
				>
					Devices
				</button>
				{open && (
					<button
						type="button"
						className="sk-btn ghost"
						disabled={loading}
						onClick={() => void load()}
					>
						Refresh
					</button>
				)}
			</div>
			{open && loading && devices === null && <div className="sk-help">Loading devices...</div>}
			{open && error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
			)}
			{open && devices !== null && (
				<ul className="sk-devices">
					{sortDevices(devices).map((d) => {
						const t = deviceRowText(d, now);
						return (
							<li key={d.id} className="sk-device">
								<div className="sk-device-main">
									<span className="sk-host-name">{t.name}</span>
									{t.own && <span className="sk-device-own">this device</span>}
									<span className="sk-help">
										{[t.created, t.lastUsed, t.expiry, t.revoked, t.connections]
											.filter((x) => x !== undefined)
											.join(" · ")}
									</span>
								</div>
								{t.canRevoke &&
									(confirmId === d.id ? (
										<div className="sk-hosts-actions">
											<span className="sk-help">{revokeConfirmText(d)}</span>
											<button
												type="button"
												className="sk-btn primary"
												disabled={busy}
												onClick={() => void revoke(d)}
											>
												Revoke
											</button>
											<button
												type="button"
												className="sk-btn ghost"
												onClick={() => setConfirmId(null)}
											>
												Keep
											</button>
										</div>
									) : (
										<button
											type="button"
											className="sk-btn ghost"
											disabled={busy}
											onClick={() => setConfirmId(d.id)}
										>
											Revoke
										</button>
									))}
							</li>
						);
					})}
				</ul>
			)}
		</div>
	);
};

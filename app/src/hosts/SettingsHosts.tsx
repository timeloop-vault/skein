// Settings > Hosts (#987): remote skeind hosts this app can connect to.

import { useState } from "react";
import { HostPairForm, type PairPrefill } from "./HostPairForm.tsx";
import { HostRow } from "./HostRow.tsx";
import type { useHosts } from "./useHosts.ts";
import "./SettingsHosts.css";

export const SettingsHosts = ({ api }: { api: ReturnType<typeof useHosts> }) => {
	const { hosts, loadError, pair, setEnabled, remove, retry } = api;
	// `null` = form closed; a key remounts it so a new prefill takes effect.
	const [form, setForm] = useState<{ key: number; prefill: PairPrefill | null } | null>(null);
	const open = (prefill: PairPrefill | null): void =>
		setForm((f) => ({ key: (f?.key ?? 0) + 1, prefill }));

	return (
		<>
			{loadError !== null && (
				<p className="sk-hosts-error" role="alert">
					Could not load hosts: {loadError}
				</p>
			)}
			{hosts.length === 0 && loadError === null && (
				<p className="sk-hosts-empty">No hosts yet. Add one to work on a remote machine.</p>
			)}
			{hosts.map((h) => (
				<HostRow
					key={h.daemonId}
					host={h}
					onSetEnabled={setEnabled}
					onRemove={remove}
					onRetry={retry}
					// The device name is this device's, not the host's: left empty.
					onRepair={(host) => open({ address: host.address, port: host.port, deviceName: "" })}
				/>
			))}
			{form === null ? (
				<div className="sk-hosts-actions">
					<button type="button" className="sk-btn" onClick={() => open(null)}>
						Add host
					</button>
				</div>
			) : (
				<HostPairForm
					key={form.key}
					prefill={form.prefill}
					onPair={pair}
					onCancel={() => setForm(null)}
				/>
			)}
		</>
	);
};

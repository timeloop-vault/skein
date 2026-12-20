// The host selector above the daemon-backed Settings panels (#987).

import { type TargetOption, targetOptions } from "./settingsTarget.ts";
import type { HostView } from "./types.ts";
import "./SettingsHostSelect.css";

const optionText = (o: TargetOption): string =>
	o.disabled ? `${o.label} (${o.reason ?? "not connected"})` : o.label;

export const SettingsHostSelect = ({
	hosts,
	selected,
	onSelect,
	lockedReason = null,
}: {
	hosts: readonly HostView[];
	/** The effective target: `null` = this computer. */
	selected: string | null;
	onSelect: (daemonId: string | null) => void;
	/** Set while a switch would drop unsaved edits: the selector is disabled and shows this. */
	lockedReason?: string | null;
}) => (
	<div className="sk-field sk-host-select">
		<label htmlFor="sk-settings-host">Settings for</label>
		<select
			id="sk-settings-host"
			className="sk-select"
			value={selected ?? ""}
			disabled={lockedReason !== null}
			onChange={(e) => onSelect(e.target.value === "" ? null : e.target.value)}
		>
			{targetOptions(hosts).map((o) => (
				<option key={o.daemonId ?? ""} value={o.daemonId ?? ""} disabled={o.disabled}>
					{optionText(o)}
				</option>
			))}
		</select>
		{lockedReason !== null && <div className="sk-help">{lockedReason}</div>}
		<div className="sk-help">
			Default agents, context limits, the context nudge and Shell &amp; environment belong to one
			computer's skeind. Everything else in Settings stays on this device.
		</div>
	</div>
);

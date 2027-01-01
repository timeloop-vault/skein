// The "Accept connections" card of Settings > This computer (#1210): the
// switch, where the listener stands, the address and the workspace root.

import "../hosts/SettingsHosts.css";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { SettingsSwitch } from "../settings/SettingsSwitch.tsx";
import "./AcceptCard.css";
import { AddressRows } from "./AddressRows.tsx";
import { FULL_LOGIN_TEXT, stateLine, switchBlocked } from "./acceptModel.ts";
import type { AcceptControls } from "./useAcceptControls.ts";
import { WorkspaceRootRow } from "./WorkspaceRootRow.tsx";

const SWITCH_ID = "accept-enabled";

export const AcceptCard = ({ controls }: { controls: AcceptControls }) => {
	const { status, address, error } = controls;
	const blocked = status && switchBlocked(status, address);
	const line = status && stateLine(status);
	// Under `--listen` the stored setting says nothing about the listener.
	const checked =
		status !== null && (status.setByStartCommand ? status.state !== "off" : status.enabled);
	return (
		<SettingsCard heading="Accept connections">
			<SettingsRow
				label="Let other computers connect to this one"
				help={
					<>
						{FULL_LOGIN_TEXT}
						{blocked && <span className="set-row-warn">{blocked}</span>}
					</>
				}
				switchId={SWITCH_ID}
				control={
					<SettingsSwitch
						id={SWITCH_ID}
						checked={checked}
						disabled={status === null || blocked !== null}
						onChange={(on) => void controls.toggle(on)}
					/>
				}
			/>
			<div className="sk-accept-state" role="status">
				<span className={`sk-host-dot ${line?.tone ?? ""}`} aria-hidden="true" />
				<div>
					<div>{line ? line.text : "Reading the setting..."}</div>
					{line?.detail && <div className="sk-accept-detail">{line.detail}</div>}
				</div>
			</div>
			{error !== null && (
				<div className="sk-hosts-error" role="alert">
					{error}
				</div>
			)}
			<AddressRows controls={controls} />
			<WorkspaceRootRow controls={controls} />
		</SettingsCard>
	);
};

// The address and port rows of "Accept connections" (#1210).

import { useRef } from "react";
import { SettingsRow } from "../settings/SettingsRows.tsx";
import { nothingHasFocus } from "../useFocusRestore.ts";
import { addressNote } from "./addressModel.ts";
import type { AcceptControls } from "./useAcceptControls.ts";

export const AddressRows = ({ controls }: { controls: AcceptControls }) => {
	const { status, options, shownAddress, portText, infoError } = controls;
	const locked = status === null || status.setByStartCommand;
	const shown = options.find((o) => o.value === shownAddress);
	const note = addressNote(shown);
	const select = useRef<HTMLSelectElement>(null);
	// The button goes away once saved; keep the keyboard on the row.
	const applyDraft = async () => {
		await controls.applyAddress();
		if (nothingHasFocus(document.activeElement, document.body)) select.current?.focus();
	};
	return (
		<>
			<SettingsRow
				wide
				label="Address"
				htmlFor="accept-address"
				help={
					<>
						The address of this computer that other computers connect to.
						{note && (
							<span className={shown?.kind === "overlay" ? "sk-accept-note" : "set-row-warn"}>
								{note}
							</span>
						)}
						{infoError && <span className="set-row-warn">{infoError}</span>}
					</>
				}
				control={
					<>
						<select
							ref={select}
							id="accept-address"
							className="sk-select"
							value={shownAddress}
							disabled={locked}
							onChange={(e) => void controls.chooseAddress(e.target.value)}
						>
							{shownAddress === "" && (
								<option value="" disabled>
									Choose an address
								</option>
							)}
							{options.map((o) => (
								<option key={o.value} value={o.value}>
									{o.label}
								</option>
							))}
						</select>
						{controls.isDraft && (
							<button type="button" className="sk-btn" onClick={() => void applyDraft()}>
								Use this address
							</button>
						)}
						<button type="button" className="sk-btn" onClick={controls.refresh}>
							Refresh
						</button>
					</>
				}
			/>
			<SettingsRow
				label="Port"
				htmlFor="accept-port"
				control={
					<input
						id="accept-port"
						className="set-text-input set-mono sk-accept-port"
						inputMode="numeric"
						value={portText}
						disabled={locked}
						onChange={(e) => controls.setPortText(e.target.value)}
						onBlur={() => void controls.commitPort()}
						onKeyDown={(e) => {
							if (e.key === "Enter") e.currentTarget.blur();
						}}
					/>
				}
			/>
		</>
	);
};

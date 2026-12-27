// One "may open rooms" switch of a host card (#1110) and its "turn on"
// question, a full-width block under the row. Off is immediate. Opening the
// question moves focus to the safe choice; closing it gives focus back to the
// switch, once that is usable again, unless the user has moved on.

import { useEffect, useLayoutEffect, useRef } from "react";
import { SettingsRow } from "../settings/SettingsRows.tsx";
import { SettingsSwitch } from "../settings/SettingsSwitch.tsx";
import type { LinkControl } from "./linkModel.ts";

interface ConfirmProps {
	id: string;
	question: string;
	allowName: string;
	keepName: string;
	held: boolean;
	onAllow: () => void;
	onKeepOff: () => void;
	/** It closed while focus was inside it. */
	onFocusLost: () => void;
}

const Confirm = (p: ConfirmProps) => {
	const box = useRef<HTMLDivElement>(null);
	const keep = useRef<HTMLButtonElement>(null);
	const lost = useRef(p.onFocusLost);
	lost.current = p.onFocusLost;
	useLayoutEffect(() => {
		const el = box.current;
		keep.current?.focus();
		// Runs before the block leaves the page, so focus is still readable.
		return () => {
			if (el?.contains(document.activeElement)) lost.current();
		};
	}, []);
	return (
		<div ref={box} className="sk-rooms-confirm" role="group" aria-labelledby={p.id}>
			<span id={p.id} className="sk-confirm-question">
				{p.question}
			</span>
			<div className="sk-hosts-actions">
				<button
					type="button"
					className="sk-btn primary"
					disabled={p.held}
					aria-label={p.allowName}
					onClick={p.onAllow}
				>
					Allow
				</button>
				<button
					ref={keep}
					type="button"
					className="sk-btn ghost"
					aria-label={p.keepName}
					onClick={p.onKeepOff}
				>
					Keep off
				</button>
			</div>
		</div>
	);
};

export const RoomsRow = ({
	id,
	label,
	help,
	control,
	held,
	asking,
	question,
	allowName,
	keepName,
	onAsk,
	onCancel,
	onSet,
}: {
	/** The switch's element id. */
	id: string;
	label: string;
	help: string;
	control: LinkControl;
	/** The card is busy or the list is reloading. */
	held: boolean;
	asking: boolean;
	question: string;
	allowName: string;
	keepName: string;
	onAsk: () => void;
	onCancel: () => void;
	onSet: (allowed: boolean) => void;
}) => {
	const giveBack = useRef(false);
	// Every render: after "Allow" the switch is disabled until the answer is in.
	useEffect(() => {
		if (!giveBack.current || asking) return;
		const active = document.activeElement;
		if (active !== null && active !== document.body) {
			giveBack.current = false;
			return;
		}
		const el = document.getElementById(id) as HTMLInputElement | null;
		if (el === null || el.disabled) return;
		giveBack.current = false;
		el.focus();
	});
	return (
		<>
			<SettingsRow
				label={label}
				help={
					<>
						{help}
						{control.why !== undefined && <span className="sk-link-note">{control.why}</span>}
					</>
				}
				switchId={id}
				control={
					<SettingsSwitch
						id={id}
						checked={control.checked}
						disabled={held || control.disabled}
						onChange={(on) => (on ? onAsk() : onSet(false))}
					/>
				}
			/>
			{asking && (
				<Confirm
					id={`${id}-question`}
					question={question}
					allowName={allowName}
					keepName={keepName}
					held={held}
					onAllow={() => {
						onCancel();
						onSet(true);
					}}
					onKeepOff={onCancel}
					onFocusLost={() => {
						giveBack.current = true;
					}}
				/>
			)}
		</>
	);
};

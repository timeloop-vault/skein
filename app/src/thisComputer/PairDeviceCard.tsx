// "Pair a device" on Settings > This computer (#1210).

import { useCallback, useEffect, useReducer, useRef } from "react";
import { SettingsCard, SettingsRow } from "../settings/SettingsRows.tsx";
import { nothingHasFocus } from "../useFocusRestore.ts";
import { deviceName } from "./acceptNotices.ts";
import { devicesOpenPairing } from "./api.ts";
import { PairSteps } from "./PairSteps.tsx";
import {
	countdownText,
	PAIRING_IDLE,
	pairingBlockedText,
	pairingFocus,
	pairingReducer,
} from "./pairingModel.ts";
import { useAcceptStatus } from "./useAcceptStatus.ts";
import { useDevicePaired } from "./useDevicePaired.ts";
import "./PairDeviceCard.css";

export const PairDeviceCard = () => {
	const status = useAcceptStatus();
	const [{ phase }, dispatch] = useReducer(pairingReducer, PAIRING_IDLE);
	const seq = useRef(0);

	useDevicePaired((p) => dispatch({ type: "paired", name: deviceName(p.name) }));

	const off = status?.state === "off";
	useEffect(() => {
		if (off) dispatch({ type: "close" });
	}, [off]);

	const counting = phase.kind === "open";
	useEffect(() => {
		if (!counting) return;
		const id = window.setInterval(() => dispatch({ type: "tick", now: Date.now() }), 1000);
		return () => window.clearInterval(id);
	}, [counting]);

	const card = useRef<HTMLDivElement>(null);
	const shown = useRef(phase.kind);
	useEffect(() => {
		const active = document.activeElement;
		const ours = nothingHasFocus(active, document.body) || card.current?.contains(active) === true;
		const to = pairingFocus(shown.current, phase.kind, ours);
		shown.current = phase.kind;
		if (to === null) return;
		const find = (selector: string) => card.current?.querySelector<HTMLElement>(selector);
		const target =
			to === "steps"
				? find(".sk-pair-device-steps button")
				: (find(`[data-pair="${to}"]:not(:disabled)`) ?? find('[data-pair="done"]'));
		target?.focus();
	}, [phase.kind]);

	const open = useCallback((): void => {
		const mine = ++seq.current;
		dispatch({ type: "request", seq: mine });
		devicesOpenPairing()
			.then((opened) => dispatch({ type: "opened", seq: mine, opened, now: Date.now() }))
			.catch((error) => dispatch({ type: "failed", seq: mine, error }));
	}, []);

	const blocked = pairingBlockedText(status);
	const opener = (label: string) => (
		<button
			data-pair="opener"
			type="button"
			className="sk-btn"
			disabled={blocked !== null}
			onClick={open}
		>
			{label}
		</button>
	);
	const done = (
		<button
			data-pair="done"
			type="button"
			className="sk-btn ghost"
			onClick={() => dispatch({ type: "close" })}
		>
			Done
		</button>
	);

	return (
		<div ref={card}>
			<SettingsCard heading="Pair a device">
				{(phase.kind === "idle" || phase.kind === "failed") && (
					<SettingsRow
						help={blocked ?? "Let another computer log in to this one."}
						control={opener("Pair a device")}
					/>
				)}
				{phase.kind === "failed" && (
					<div className="sk-pair-device-error" role="alert">
						{phase.error}
					</div>
				)}
				{phase.kind === "opening" && <SettingsRow help="Making a code…" control={done} />}
				{phase.kind === "open" && status && (
					<>
						<PairSteps pairing={phase.pairing} status={status} />
						<SettingsRow help={countdownText(phase.expiresMs, phase.now)} control={done} />
					</>
				)}
				{phase.kind === "expired" && (
					<SettingsRow
						help={blocked ?? "The code has run out."}
						control={
							<>
								{opener("New code")}
								{done}
							</>
						}
					/>
				)}
				{phase.kind === "paired" && (
					<SettingsRow label={`${phase.name} is paired`} control={done} />
				)}
				<span className="sk-pair-device-announce" role="status">
					{phase.kind === "paired" ? `${phase.name} is paired` : ""}
				</span>
			</SettingsCard>
		</div>
	);
};

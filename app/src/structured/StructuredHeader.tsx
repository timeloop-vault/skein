// The 32px bar above the structured transcript (#938): tags, the mode and
// model pickers (#947), the context meter and the switch
// back to the terminal.

import { useState } from "react";
import type { Harness, Room } from "../types.ts";
import { setHarnessFrontEnd } from "./api.ts";
import { OptionPicker } from "./OptionPicker.tsx";
import { fmtK, meterReading } from "./promptLogic.ts";
import { MODE_OPTION_ID, MODEL_OPTION_ID, pickerModel } from "./sessionOptions.ts";
import type { TranscriptState } from "./transcript.ts";
import "./header.css";

interface Props {
	room: Room;
	harness: Harness;
	state: TranscriptState;
}

export const StructuredHeader = ({ room, harness, state }: Props) => {
	const [confirming, setConfirming] = useState(false);
	const [meterOpen, setMeterOpen] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const [busy, setBusy] = useState(false);
	const usage = state.usage;
	const reading = usage ? meterReading(usage.used, usage.size) : null;

	const toTerminal = () => {
		setBusy(true);
		setError(null);
		setHarnessFrontEnd(room.id, harness.id, "pty")
			.then(() => setConfirming(false))
			.catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)))
			.finally(() => setBusy(false));
	};
	const onOpen = () => (state.turnActive ? setConfirming(true) : toTerminal());

	return (
		<>
			<div className="sv-hbar">
				<span className="sv-tag">structured</span>
				<span className="sv-tag dim">experimental</span>
				{state.sessionId ? <span className="sv-sid">{state.sessionId}</span> : null}
				<span className="sv-hsep" />
				<OptionPicker
					harnessId={harness.id}
					name="mode"
					model={pickerModel(state.configOptions, MODE_OPTION_ID)}
				/>
				<OptionPicker
					harnessId={harness.id}
					name="model"
					model={pickerModel(state.configOptions, MODEL_OPTION_ID)}
				/>
				{usage && reading ? (
					<span className="sv-menu">
						<button
							type="button"
							className={`sv-meter${meterOpen ? " open" : ""}`}
							title="Context"
							onClick={() => setMeterOpen((o) => !o)}
						>
							<span className="sv-meter-bar">
								<span
									className={`sv-meter-fill ${reading.level}`}
									style={{ width: `${Math.min(reading.pct, 100)}%` }}
								/>
							</span>
							<span>
								{fmtK(usage.used)} / {fmtK(usage.size)} · {reading.pct}%
							</span>
						</button>
						{meterOpen ? (
							<div className="sv-pop left">
								<div className="sv-kv">
									<div className="sv-kv-title">context</div>
									<div className="sv-kv-row">
										<span>used</span>
										<span>{usage.used.toLocaleString("en-US")} tokens</span>
									</div>
									<div className="sv-kv-row">
										<span>size</span>
										<span>{usage.size.toLocaleString("en-US")} tokens</span>
									</div>
									<div className="sv-kv-row">
										<span>percent</span>
										<span>{reading.pct}%</span>
									</div>
									{usage.cost ? (
										<div className="sv-kv-row">
											<span>cost</span>
											<span>
												{usage.cost.amount.toFixed(2)} {usage.cost.currency}
											</span>
										</div>
									) : null}
								</div>
							</div>
						) : null}
					</span>
				) : null}
				<span className="sv-grow" />
				<button type="button" className="sv-hbtn" disabled={busy} onClick={onOpen}>
					<span className="sv-glyph">&gt;_</span>
					<span>Open in terminal</span>
				</button>
			</div>
			{confirming ? (
				<div className="sv-hwarn">
					<span>This interrupts the running turn. The conversation continues in the terminal.</span>
					<span className="sv-grow" />
					<button type="button" className="sv-btn primary" disabled={busy} onClick={toTerminal}>
						Open in terminal
					</button>
					<button type="button" className="sv-btn" onClick={() => setConfirming(false)}>
						Keep
					</button>
				</div>
			) : null}
			{error ? <div className="sv-hwarn err">Could not switch: {error}</div> : null}
		</>
	);
};

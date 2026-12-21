// Settings → About: the updater's HTTP proxy (#614).

import { useEffect, useState } from "react";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import {
	describeEffective,
	type UpdaterProxyDto,
	updaterProxyGet,
	updaterProxySet,
} from "./updaterProxy.ts";
import "./settings/SettingsControls.css";

const errText = (err: unknown): string => (err instanceof Error ? err.message : String(err));

export const UpdaterProxyField = () => {
	const [dto, setDto] = useState<UpdaterProxyDto | undefined>(undefined);
	const [text, setText] = useState("");
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | undefined>(undefined);

	useEffect(() => {
		void updaterProxyGet()
			.then((d) => {
				setDto(d);
			})
			.catch((err: unknown) => setError(errText(err)));
	}, []);

	const save = (value: string | null) => {
		setError(undefined);
		setBusy(true);
		void updaterProxySet(value)
			.then((d) => {
				setDto(d);
				setText("");
			})
			.catch((err: unknown) => setError(errText(err)))
			.finally(() => setBusy(false));
	};

	return (
		<SettingsRow
			label="Update proxy"
			htmlFor="sk-updater-proxy"
			help={
				<>
					{error && <div className="err">{error}</div>}
					{dto?.loadWarning && (
						<div className="err">
							updater.json could not be read and was ignored: {dto.loadWarning}
						</div>
					)}
					<div>
						Leave empty to use the proxy environment variables or the system's manual proxy.
					</div>
					{dto?.setting != null && <div>Current: {dto.setting}</div>}
					{dto && <div>{describeEffective(dto.effective)}</div>}
				</>
			}
			control={
				<div className="set-proxy-edit">
					<input
						id="sk-updater-proxy"
						className="sk-input"
						value={text}
						placeholder="host:port or http://host:port"
						spellCheck={false}
						onChange={(e) => setText(e.target.value)}
					/>
					{text.trim() !== "" && (
						<button
							type="button"
							className="sk-btn"
							disabled={busy}
							onClick={() => save(text.trim())}
						>
							Save
						</button>
					)}
					{dto?.setting != null && (
						<button type="button" className="sk-btn" disabled={busy} onClick={() => save(null)}>
							Clear
						</button>
					)}
				</div>
			}
		/>
	);
};

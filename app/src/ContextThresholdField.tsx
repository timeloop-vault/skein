// Settings → the context-size threshold (#368). Stored in settings.json
// (`SpawnSettings.contextThreshold`); null = off.

import { useEffect, useState } from "react";
import { parseTokenCount, thresholdDisplay, thresholdTextChanged } from "./contextSize.ts";
import { queueSettingsWrite } from "./envProfileStore.ts";
import { useSettingsDaemon, useSettingsInvoke } from "./hosts/settingsDaemon.ts";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import type { SpawnSettings, SpawnSettingsPayload } from "./types.ts";

const show = thresholdDisplay;

export const ContextThresholdField = ({
	value,
	loaded,
	onSpawnSettings,
}: {
	value: number | null | undefined;
	/** False while the first settings load is in flight. */
	loaded: boolean;
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
}) => {
	const call = useSettingsInvoke();
	const settingsDaemon = useSettingsDaemon();
	const [text, setText] = useState(show(value));
	const [invalid, setInvalid] = useState(false);
	const [error, setError] = useState<string | null>(null);

	useEffect(() => {
		setText(show(value));
		setInvalid(false);
	}, [value]);

	const commit = async () => {
		if (!thresholdTextChanged(text, value)) {
			setInvalid(false);
			return;
		}
		const parsed = parseTokenCount(text);
		if (parsed === "invalid") {
			setInvalid(true);
			return;
		}
		setInvalid(false);
		if (parsed === (value ?? null)) {
			setText(show(value));
			return;
		}
		setError(null);
		try {
			// Re-read inside the shared write chain, so a Shell & environment
			// save (or a profile switch) that landed first is not overwritten
			// by whatever settings object this component last rendered with.
			await queueSettingsWrite(async () => {
				const current = await call<SpawnSettingsPayload>("spawn_settings_load");
				await onSpawnSettings({ ...current.settings, contextThreshold: parsed });
			}, settingsDaemon?.daemon ?? null);
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
		}
	};

	return (
		<SettingsRow
			label="Default threshold"
			htmlFor="sk-context-threshold"
			help={
				<>
					Tokens, used when no per-agent limit matches.
					{invalid && (
						<span className="sk-default-agent-note err">
							Enter a count above 0, like 150000, 150k or 1.2M (empty turns it off).
						</span>
					)}
					{error && <span className="sk-default-agent-note err">{error}</span>}
				</>
			}
			control={
				<input
					id="sk-context-threshold"
					className="set-text-input set-text-input-inline"
					placeholder="e.g. 150k"
					disabled={!loaded}
					value={text}
					onChange={(e) => {
						setText(e.target.value);
						setInvalid(false);
					}}
					onBlur={() => void commit()}
					onKeyDown={(e) => {
						if (e.key === "Enter") void commit();
					}}
				/>
			}
		/>
	);
};

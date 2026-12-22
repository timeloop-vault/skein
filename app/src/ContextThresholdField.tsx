// Settings → the context-size threshold (#368). Stored in settings.json
// (`SpawnSettings.contextThreshold`); null = off.

import { useEffect, useRef, useState } from "react";
import { parseTokenCount, thresholdDisplay } from "./contextSize.ts";
import { createPendingValue } from "./pendingValue.ts";
import { SettingsRow } from "./settings/SettingsRows.tsx";
import { useContextWrite } from "./settings/useContextWrite.ts";
import type { SpawnSettings } from "./types.ts";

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
	const { write, error } = useContextWrite(onSpawnSettings);
	const [text, setText] = useState(show(value));
	const [invalid, setInvalid] = useState(false);
	const [pending] = useState(() => createPendingValue<number | null>());
	const textRef = useRef(text);
	const valueRef = useRef(value ?? null);
	valueRef.current = value ?? null;
	/** Typed since the last commit. */
	const dirtyRef = useRef(false);

	const display = (next: string) => {
		textRef.current = next;
		setText(next);
	};

	// Follow the saved value, but never over newer typing or a newer request.
	// biome-ignore lint/correctness/useExhaustiveDependencies: runs when the saved value changes
	useEffect(() => {
		if (dirtyRef.current) return;
		display(show(pending.latest(value ?? null)));
		setInvalid(false);
	}, [value]);

	const commit = () => {
		if (!dirtyRef.current && textRef.current === show(valueRef.current)) {
			setInvalid(false);
			return;
		}
		const parsed = parseTokenCount(textRef.current);
		if (parsed === "invalid") {
			setInvalid(true);
			return;
		}
		setInvalid(false);
		dirtyRef.current = false;
		if (parsed === pending.latest(valueRef.current)) {
			display(show(parsed));
			return;
		}
		void pending.track(parsed, () => write(() => ({ contextThreshold: parsed })));
	};

	// Escape closes Settings without a blur; flush a typed value on unmount.
	// biome-ignore lint/correctness/useExhaustiveDependencies: mount-once flush reading refs
	useEffect(() => {
		return () => {
			if (dirtyRef.current) commit();
		};
	}, []);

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
					{error && (
						<span className="sk-default-agent-note err" role="alert">
							{error}
						</span>
					)}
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
						dirtyRef.current = true;
						display(e.target.value);
						setInvalid(false);
					}}
					onBlur={commit}
					onKeyDown={(e) => {
						if (e.key === "Enter") commit();
					}}
				/>
			}
		/>
	);
};

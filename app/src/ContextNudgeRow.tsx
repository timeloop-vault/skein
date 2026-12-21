// Settings → Context → "Context limit nudge" card (#689, #1039). Unlike the registry nudges this
// one is sent by the daemon, so it lives in settings.json
// (`SpawnSettings.contextNudge`), saved like `contextThreshold`.

import { useEffect, useRef, useState } from "react";
import { bodyToStore, DEFAULT_CONTEXT_NUDGE, effectiveBody, isCustomBody } from "./contextNudge.ts";
import { getContextNudge, useContextNudge } from "./contextNudgeStore.ts";
import { useContextThreshold } from "./contextThresholdStore.ts";
import { queueSettingsWrite } from "./envProfileStore.ts";
import { useSettingsDaemon, useSettingsInvoke } from "./hosts/settingsDaemon.ts";
import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import { SettingsSwitch } from "./settings/SettingsSwitch.tsx";
import type { SpawnSettings, SpawnSettingsPayload } from "./types.ts";
import "./ContextNudgeRow.css";

export const ContextNudgeRow = ({
	onSpawnSettings,
}: {
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
}) => {
	const call = useSettingsInvoke();
	// On a remote daemon the value comes from its own loaded settings, never
	// from the stores that mirror the local daemon.
	const remote = useSettingsDaemon();
	const localStored = useContextNudge();
	const localLimit = useContextThreshold();
	const stored = remote ? (remote.settings?.contextNudge ?? DEFAULT_CONTEXT_NUDGE) : localStored;
	const limit = remote ? (remote.settings?.contextThreshold ?? null) : localLimit;
	const storedRef = useRef(stored);
	storedRef.current = stored;
	const resolved = effectiveBody(stored.body);
	const [draft, setDraft] = useState(resolved);
	const [error, setError] = useState<string | null>(null);
	const draftRef = useRef(draft);
	const resolvedRef = useRef(resolved);

	// Follow the saved text when it changes from outside this row's typing
	// (Reset, another window); it never changes mid-keystroke.
	useEffect(() => {
		setDraft(resolved);
		draftRef.current = resolved;
		resolvedRef.current = resolved;
	}, [resolved]);

	// Re-read the settings inside the shared write chain, so only the nudge
	// changes and a Shell & environment save that landed first is kept.
	const save = async (patch: { enabled?: boolean; body?: string | null }) => {
		setError(null);
		try {
			await queueSettingsWrite(async () => {
				const current = await call<SpawnSettingsPayload>("spawn_settings_load");
				const base =
					current.settings.contextNudge ?? (remote ? DEFAULT_CONTEXT_NUDGE : getContextNudge());
				await onSpawnSettings({
					...current.settings,
					contextNudge: {
						enabled: patch.enabled ?? base.enabled,
						body: patch.body === undefined ? base.body : patch.body,
					},
				});
			}, remote?.daemon ?? null);
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
		}
	};

	const commit = () => {
		const next = bodyToStore(draft);
		if (next === stored.body) {
			if (next === null) setDraft(resolved);
			return;
		}
		void save({ body: next });
	};

	// Escape closes Settings without a blur; flush the draft on unmount.
	// biome-ignore lint/correctness/useExhaustiveDependencies: mount-once flush reading refs
	useEffect(() => {
		return () => {
			if (draftRef.current !== resolvedRef.current) {
				const next = bodyToStore(draftRef.current);
				if (next !== storedRef.current.body) void save({ body: next });
			}
		};
	}, []);

	return (
		<SettingsCard heading="Context limit nudge">
			<SettingsRow
				label="Nudge harnesses"
				switchId="sk-context-nudge-enabled"
				help="Tell a harness when it passes its limit."
				control={
					<SettingsSwitch
						id="sk-context-nudge-enabled"
						checked={stored.enabled}
						onChange={(enabled) => void save({ enabled })}
					/>
				}
			/>
			<SettingsRow
				wide
				label="Message"
				htmlFor="sk-context-nudge-body"
				help={
					<>
						Sent by Skein once when a harness's context passes its limit. {"{tokens}"} and{" "}
						{"{limit}"} are replaced with the numbers.
						{limit === null && (
							<span className="sk-ctxnudge-muted">
								{" "}
								Never fires until a limit is set: see "Default threshold" on this page.
							</span>
						)}
					</>
				}
				control={
					<div className="sk-ctxnudge-body-col">
						<textarea
							id="sk-context-nudge-body"
							className="set-text-input sk-ctxnudge-body"
							spellCheck={false}
							rows={4}
							value={draft}
							disabled={!stored.enabled}
							onChange={(e) => {
								setDraft(e.target.value);
								draftRef.current = e.target.value;
							}}
							onBlur={commit}
						/>
						<div className="sk-ctxnudge-actions">
							{isCustomBody(stored.body) && <span className="sk-ctxnudge-edited">edited</span>}
							<button
								type="button"
								className="sk-btn ghost"
								disabled={stored.body === null}
								onClick={() => void save({ body: null })}
							>
								Reset to default
							</button>
						</div>
						{error && <div className="sk-default-agent-note err">{error}</div>}
					</div>
				}
			/>
		</SettingsCard>
	);
};

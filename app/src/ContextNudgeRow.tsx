// Settings → Context → "Context limit nudge" card (#689, #1039). Unlike the registry nudges this
// one is sent by the daemon, so it lives in settings.json
// (`SpawnSettings.contextNudge`), saved like `contextThreshold`.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { getContextLimits, subscribeContextLimits } from "./contextLimitsStore.ts";
import {
	bodyToStore,
	type ContextNudgeSettings,
	DEFAULT_CONTEXT_NUDGE,
	DEFAULT_CONTEXT_NUDGE_BODY,
	effectiveBody,
	isCustomBody,
} from "./contextNudge.ts";
import { getContextNudge, useContextNudge } from "./contextNudgeStore.ts";
import { useContextThreshold } from "./contextThresholdStore.ts";
import { useSettingsDaemon } from "./hosts/settingsDaemon.ts";
import { createPendingValue } from "./pendingValue.ts";
import { keepFocus } from "./settings/ContextLimitDetail.tsx";
import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import { SettingsSwitch } from "./settings/SettingsSwitch.tsx";
import { useContextWrite } from "./settings/useContextWrite.ts";
import type { SpawnSettings } from "./types.ts";
import "./ContextNudgeRow.css";

export const ContextNudgeRow = ({
	onSpawnSettings,
}: {
	onSpawnSettings: (next: SpawnSettings) => Promise<void>;
}) => {
	// On a remote daemon the value comes from its own loaded settings, never
	// from the stores that mirror the local daemon.
	const remote = useSettingsDaemon();
	const localStored = useContextNudge();
	const localThreshold = useContextThreshold();
	const localLimits = useSyncExternalStore(subscribeContextLimits, getContextLimits);
	const stored = remote ? (remote.settings?.contextNudge ?? DEFAULT_CONTEXT_NUDGE) : localStored;
	const threshold = remote ? (remote.settings?.contextThreshold ?? null) : localThreshold;
	const limits = remote ? (remote.settings?.contextLimits ?? []) : localLimits;
	const { write, busy, error } = useContextWrite(onSpawnSettings);
	const [pending] = useState(() => createPendingValue<string | null>());
	// The textarea's own text; null = show the saved one. It outlives a save
	// until the saved text matches it, so neither a late echo nor a failed
	// write takes away what was typed.
	const [edit, setEdit] = useState<string | null>(null);
	const [open, setOpen] = useState(false);
	const shown = open && stored.enabled;
	const areaRef = useRef<HTMLTextAreaElement>(null);
	const editButtonRef = useRef<HTMLButtonElement>(null);
	const editRef = useRef(edit);
	const storedRef = useRef(stored);
	storedRef.current = stored;

	const type = (next: string | null) => {
		editRef.current = next;
		setEdit(next);
	};

	useEffect(() => {
		if (!busy && editRef.current === effectiveBody(stored.body)) {
			editRef.current = null;
			setEdit(null);
		}
	}, [busy, stored.body]);

	useEffect(() => {
		if (!stored.enabled) setOpen(false);
	}, [stored.enabled]);

	useEffect(() => {
		if (shown) areaRef.current?.focus();
	}, [shown]);

	// The write reloads the settings, so only the given field changes.
	const save = (patch: Partial<ContextNudgeSettings>) =>
		write((current) => ({
			contextNudge: {
				...(current.contextNudge ?? (remote ? DEFAULT_CONTEXT_NUDGE : getContextNudge())),
				...patch,
			},
		}));

	const saveBody = (body: string | null) => void pending.track(body, () => save({ body }));

	const commit = () => {
		if (editRef.current === null) return;
		const next = bodyToStore(editRef.current);
		if (next === null) type(DEFAULT_CONTEXT_NUDGE_BODY);
		if (next !== pending.latest(storedRef.current.body)) saveBody(next);
	};

	const reset = () => {
		if (pending.latest(storedRef.current.body) !== null) {
			type(DEFAULT_CONTEXT_NUDGE_BODY);
			saveBody(null);
		} else {
			// Only unsaved text to drop; the default is already stored or on its way.
			type(isCustomBody(storedRef.current.body) ? DEFAULT_CONTEXT_NUDGE_BODY : null);
		}
		// Reset disables itself, so hand the focus on first.
		const next = stored.enabled
			? editButtonRef.current
			: document.getElementById("sk-context-nudge-enabled");
		next?.focus();
	};

	// Escape closes Settings without a blur; flush the text on unmount.
	// biome-ignore lint/correctness/useExhaustiveDependencies: mount-once flush reading refs
	useEffect(() => {
		return () => commit();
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
				label="Message"
				help={
					<>
						{"{tokens}"} and {"{limit}"} are replaced with the numbers.
						{threshold === null && limits.length === 0 && (
							<span className="sk-ctxnudge-muted">
								{" "}
								Never fires until a limit is set on this page.
							</span>
						)}
					</>
				}
				control={
					<>
						{isCustomBody(stored.body) && <span className="sk-ctxnudge-edited">edited</span>}
						<button
							type="button"
							className="sk-btn sk-ctxnudge-btn"
							disabled={
								pending.latest(stored.body) === null &&
								(edit === null || bodyToStore(edit) === null)
							}
							// A blur would save the typed text just before it is reset.
							onMouseDown={keepFocus}
							onClick={reset}
						>
							Reset to default
						</button>
						<button
							ref={editButtonRef}
							type="button"
							className="sk-btn sk-ctxnudge-btn"
							aria-expanded={shown}
							aria-controls="sk-context-nudge-editor"
							disabled={!stored.enabled}
							onClick={() => {
								if (shown) commit();
								setOpen(!shown);
							}}
						>
							{shown ? "Done" : "Edit"}
						</button>
					</>
				}
			/>
			<div id="sk-context-nudge-editor" className="sk-ctxnudge-under" hidden={!shown}>
				<textarea
					ref={areaRef}
					aria-label="Nudge message"
					className="set-text-input sk-ctxnudge-body"
					spellCheck={false}
					rows={4}
					value={edit ?? effectiveBody(stored.body)}
					onChange={(e) => type(e.target.value)}
					onBlur={commit}
				/>
			</div>
			{error && (
				<div className="sk-ctxnudge-under sk-default-agent-note err" role="alert">
					{error}
				</div>
			)}
		</SettingsCard>
	);
};

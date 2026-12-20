// Settings → Shell & environment (issues #72, #3, #1).
//
// The problem this exists to solve is not really "PATH is wrong" — it
// is that the resolved harness environment was observable NOWHERE. The
// only record was a log line in a daily-rotating file, and it printed
// the probe's output, i.e. the value *before* Skein's own additions. So
// "a tool works in my terminal but not in a harness" was unanswerable
// by inspection, and the only fix for a missing directory was a code
// change and a release.
//
// Hence the shape: the preview comes first and is built by the same
// Rust that builds a real child's environment, then the knobs.

import { useCallback, useEffect, useRef, useState } from "react";
import { getContextLimits } from "./contextLimitsStore.ts";
import { DEFAULT_CONTEXT_NUDGE } from "./contextNudge.ts";
import { getContextNudge } from "./contextNudgeStore.ts";
import { getContextThreshold } from "./contextThresholdStore.ts";
import { EnvProfilesPanel } from "./EnvProfilesPanel.tsx";
import {
	envProfileState,
	queueSettingsWrite,
	recordSavedRenames,
	useEnvProfiles,
} from "./envProfileStore.ts";
import {
	activeOnSave,
	dropRename,
	finalRenames,
	normalizeProfiles,
	profileNames,
	type Renames,
	recordRename,
	resolveRenamed,
	validateProfiles,
} from "./envProfiles.ts";
import { useSettingsDaemon, useSettingsInvoke } from "./hosts/settingsDaemon.ts";
import { CAPTURE_OPTIONS } from "./spawnEnv/constants.ts";
import { EnvPreviewSection } from "./spawnEnv/EnvPreviewSection.tsx";
import { EnvToggles } from "./spawnEnv/EnvToggles.tsx";
import { EnvVarList, StringList } from "./spawnEnv/lists.tsx";
import type { CaptureMode, EnvPreview, HarnessConfigStatus, SpawnSettings } from "./types.ts";
import "./SpawnEnvPanel.css";

interface SpawnEnvPanelProps {
	settings: SpawnSettings | null;
	degraded: string | null;
	settingsPath: string;
	onSave: (next: SpawnSettings) => Promise<void>;
	/** Lets the modal refuse to close over unsaved edits — this is the
	 *  only save-required form in Settings; everything else applies
	 *  instantly, so dismissing used to be lossless. */
	onDirtyChange: (dirty: boolean) => void;
}

// Settings saved by other sections (the threshold, #368; the context nudge,
// #689): when only those moved, the draft keeps its unsaved edits.
const withoutOtherSections = (s: SpawnSettings): string =>
	JSON.stringify({ ...s, contextThreshold: null, contextNudge: null, contextLimits: null });

const otherSections = (s: SpawnSettings): string =>
	JSON.stringify([s.contextThreshold ?? null, s.contextNudge ?? null, s.contextLimits ?? null]);

const onlyOtherSectionsChanged = (a: SpawnSettings, b: SpawnSettings): boolean =>
	otherSections(a) !== otherSections(b) && withoutOtherSections(a) === withoutOtherSections(b);

export const SpawnEnvPanel = ({ settings, degraded, settingsPath, onSave }: SpawnEnvPanelProps) => {
	const [draft, setDraft] = useState<SpawnSettings | null>(settings);
	const [preview, setPreview] = useState<EnvPreview | null>(null);
	const [harnessConfig, setHarnessConfig] = useState<HarnessConfigStatus | null>(null);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);

	// Adopt whatever the backend last confirmed. Keyed on the object
	// identity, which only changes on a successful load or save — so
	// this never clobbers half-typed edits.
	// The active profile can also change from the status-bar chip or the
	// palette, so the store — not `settings` — is its source of truth here.
	// On a remote daemon (#987) the active profile is that daemon's own, and
	// the module stores mirror the LOCAL one: `loaded` stays false there, which
	// switches every store-following effect below off.
	const call = useSettingsInvoke();
	const settingsDaemon = useSettingsDaemon();
	const remote = settingsDaemon !== null;
	const local = useEnvProfiles();
	const storeActive = remote ? (settings?.activeEnvProfile ?? null) : local.active;
	const loaded = remote ? false : local.loaded;
	const baseActive = useRef<string | null>(storeActive);
	const prevSettings = useRef<SpawnSettings | null>(settings);
	// Profiles renamed in this draft (original -> current), for the active
	// selection and per-harness overrides (#619). Reset when the draft re-adopts.
	const renames = useRef<Renames>({});
	const withStoreActive = useCallback(
		(s: SpawnSettings | null): SpawnSettings | null =>
			s && loaded ? { ...s, activeEnvProfile: storeActive } : s,
		[loaded, storeActive],
	);
	// biome-ignore lint/correctness/useExhaustiveDependencies: adopt on a new `settings` only
	useEffect(() => {
		const prev = prevSettings.current;
		prevSettings.current = settings;
		// The Agents and Nudges sections save contextThreshold and contextNudge
		// on their own. When only those moved, keep the draft's unsaved edits
		// and take just the new values, instead of re-adopting and wiping them.
		if (prev && settings && onlyOtherSectionsChanged(prev, settings)) {
			setDraft((d) =>
				d
					? {
							...d,
							contextThreshold: settings.contextThreshold ?? null,
							...(settings.contextNudge ? { contextNudge: settings.contextNudge } : {}),
							contextLimits: settings.contextLimits ?? null,
						}
					: d,
			);
			return;
		}
		baseActive.current = storeActive;
		renames.current = {};
		setDraft(withStoreActive(settings));
	}, [settings]);
	useEffect(() => {
		if (!loaded) return;
		const prev = baseActive.current;
		baseActive.current = storeActive;
		const incoming = resolveRenamed(renames.current, storeActive);
		setDraft((d) =>
			d && (d.activeEnvProfile ?? null) === resolveRenamed(renames.current, prev)
				? { ...d, activeEnvProfile: incoming }
				: d,
		);
	}, [loaded, storeActive]);

	const refreshPreview = useCallback(async () => {
		try {
			const next = await call<EnvPreview>("spawn_env_preview");
			setPreview(next);
			return next;
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
			return null;
		}
	}, [call]);

	useEffect(() => {
		void refreshPreview();
	}, [refreshPreview]);

	// The shipped bundle resolves once at boot and cannot move while
	// the app runs, so this is read once rather than followed.
	useEffect(() => {
		call<HarnessConfigStatus>("harness_config_status")
			.then(setHarnessConfig)
			.catch((err: unknown) => {
				setError(err instanceof Error ? err.message : String(err));
			});
	}, [call]);

	// The probe runs on a helper thread, so a preview taken immediately
	// after a save or re-probe can still read "pending". Follow it until
	// it settles rather than showing a state that is about to be wrong.
	const followProbe = useCallback(async () => {
		for (let attempt = 0; attempt < 12; attempt++) {
			const next = await refreshPreview();
			if (next?.probe.state !== "pending") return;
			await new Promise((resolve) => setTimeout(resolve, 250));
		}
	}, [refreshPreview]);

	const baseline = withStoreActive(settings);
	const dirty =
		draft !== null && baseline !== null && JSON.stringify(draft) !== JSON.stringify(baseline);

	const save = async () => {
		if (!draft) return;
		setBusy(true);
		setError(null);
		try {
			// Drop blank rows the user added and never filled in, so an
			// empty box can't become a permanent no-op entry in the file.
			const normalized = normalizeProfiles(draft);
			const names = profileNames(normalized);
			const applied = finalRenames(renames.current, names);
			// Inside the shared write chain, so a chip switch that landed
			// first is read here and one queued after sees the new names.
			await queueSettingsWrite(async () => {
				const wanted =
					activeOnSave(
						draft.activeEnvProfile,
						baseActive.current,
						remote ? baseActive.current : envProfileState().active,
						renames.current,
					)?.trim() ?? null;
				await onSave({
					...normalized,
					activeEnvProfile: wanted !== null && names.includes(wanted) ? wanted : null,
					shell: draft.shell?.trim() ? draft.shell.trim() : null,
					pathPrepend: draft.pathPrepend.map((p) => p.trim()).filter(Boolean),
					extraEnv: draft.extraEnv.filter((v) => v.key.trim()),
					// Not this panel's setting: take the latest saved value,
					// never the draft's possibly older copy.
					// (A remote daemon's come from its own loaded settings.)
					contextThreshold: remote ? (settings?.contextThreshold ?? null) : getContextThreshold(),
					contextNudge: remote
						? (settings?.contextNudge ?? DEFAULT_CONTEXT_NUDGE)
						: getContextNudge(),
					contextLimits: remote ? (settings?.contextLimits ?? null) : getContextLimits(),
				});
				// Renames map the LOCAL harness overrides: not for a remote save.
				if (!remote) recordSavedRenames(applied);
			}, settingsDaemon?.daemon ?? null);
			await followProbe();
		} catch (err) {
			setError(err instanceof Error ? err.message : String(err));
		} finally {
			setBusy(false);
		}
	};

	const reprobe = async () => {
		setBusy(true);
		try {
			await call("spawn_env_reprobe");
			await followProbe();
		} finally {
			setBusy(false);
		}
	};

	if (!draft) {
		return <div className="sk-help">Loading environment settings…</div>;
	}

	// Windows has no login shell to ask, so the capture controls do
	// nothing there and the shell setting only feeds new Shell harnesses.
	const canProbe = preview?.probe.state !== "not_applicable";

	return (
		<div className="sk-env">
			{degraded && <div className="sk-env-banner sk-env-err">{degraded}</div>}
			{error && <div className="sk-env-banner sk-env-err">{error}</div>}

			<EnvPreviewSection preview={preview} busy={busy} onReprobe={() => void reprobe()} />

			<div className="sk-field">
				<label>Additional directories</label>
				<div className="sk-help">
					Prepended to whatever your shell reported. <code>~</code>, <code>$VAR</code> and{" "}
					<code>%VAR%</code> are expanded; directories that don't exist are skipped rather than
					silently breaking the rest of PATH. Skein never replaces the captured PATH — a mistyped
					replacement is a state you can't recover from inside the app.
				</div>
				<StringList
					items={draft.pathPrepend}
					placeholder="~/tools/bin"
					addLabel="Add directory"
					onChange={(pathPrepend) => setDraft({ ...draft, pathPrepend })}
				/>
			</div>

			<div className="sk-field">
				<label>How to capture</label>
				<select
					className="sk-select"
					value={draft.capture}
					disabled={!canProbe}
					onChange={(e) => setDraft({ ...draft, capture: e.target.value as CaptureMode })}
				>
					{CAPTURE_OPTIONS.map((o) => (
						<option key={o.value} value={o.value}>
							{o.label}
						</option>
					))}
				</select>
				<div className="sk-help">
					{canProbe
						? CAPTURE_OPTIONS.find((o) => o.value === draft.capture)?.desc
						: "Windows has no login shell to ask. Skein re-reads your system and user PATH from the registry on every spawn — so a PATH you just changed takes effect without a reboot — and unions it with the environment Skein was launched with."}
				</div>
			</div>

			<div className="sk-field">
				<label>Shell</label>
				<input
					className="sk-input"
					value={draft.shell ?? ""}
					placeholder="Automatic ($SHELL)"
					spellCheck={false}
					onChange={(e) => setDraft({ ...draft, shell: e.target.value })}
				/>
				<div className="sk-help">
					Absolute path to a shell binary — a path, not a command line.{" "}
					{canProbe
						? "Used both to ask for your PATH and for new Shell harnesses."
						: "Used for new Shell harnesses."}{" "}
					Takes effect for new Shell harnesses and for the Enter-for-shell prompt on any harness
					that has exited; existing harnesses keep the shell they were created with. A path that
					isn't a runnable file is saved but ignored, and flagged above.
				</div>
			</div>

			<div className="sk-field">
				<label>Extra environment variables</label>
				<div className="sk-help">
					Forced into every harness. Useful for things a GUI launch loses — <code>JAVA_HOME</code>,{" "}
					<code>NVM_DIR</code>, a token your rc file sets conditionally.
				</div>
				<EnvVarList
					items={draft.extraEnv}
					onChange={(extraEnv) => setDraft({ ...draft, extraEnv })}
				/>
			</div>

			<EnvProfilesPanel
				draft={draft}
				setDraft={setDraft}
				onRename={(from, to) => {
					renames.current = recordRename(renames.current, from, to);
				}}
				onDelete={(name) => {
					renames.current = dropRename(renames.current, name);
				}}
			/>

			<EnvToggles
				draft={draft}
				setDraft={setDraft}
				harnessConfig={harnessConfig}
				preview={preview}
			/>

			<div className="sk-env-actions">
				<button
					type="button"
					className="sk-btn primary"
					onClick={() => void save()}
					disabled={!dirty || busy || validateProfiles(draft.envProfiles ?? []) !== null}
				>
					{busy ? "Saving…" : "Save environment"}
				</button>
				<button
					type="button"
					className="sk-btn"
					onClick={() => setDraft(withStoreActive(settings))}
					disabled={!dirty || busy}
				>
					Revert
				</button>
				<span className="sk-env-note">
					{dirty ? "Unsaved changes" : "Applies to the next harness you spawn"}
				</span>
			</div>
			<div className="sk-help sk-env-file">{settingsPath}</div>
		</div>
	);
};

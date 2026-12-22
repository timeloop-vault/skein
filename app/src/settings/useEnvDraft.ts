// The Environment page's one draft (issues #72, #3, #1, #1040): the adopt
// effects, the dirty flag, save, discard and re-probe, moved out of the panel
// unchanged so the cards can each be their own file.

import { useCallback, useEffect, useRef, useState } from "react";
import { getContextLimits } from "../contextLimitsStore.ts";
import { DEFAULT_CONTEXT_NUDGE } from "../contextNudge.ts";
import { getContextNudge } from "../contextNudgeStore.ts";
import { getContextThreshold } from "../contextThresholdStore.ts";
import {
	envProfileState,
	queueSettingsWrite,
	recordSavedRenames,
	useEnvProfiles,
} from "../envProfileStore.ts";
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
} from "../envProfiles.ts";
import { useSettingsDaemon, useSettingsInvoke } from "../hosts/settingsDaemon.ts";
import { copyInstant, draftDiffers, instantFingerprint } from "../spawnEnv/instantSettings.ts";
import type { EnvPreview, SpawnSettings, SpawnSettingsPayload } from "../types.ts";

// Settings saved by other sections (the threshold, #368; the context nudge,
// #689; the instant switches, #1040): when only those moved, the draft keeps
// its unsaved edits.
const withoutOtherSections = (s: SpawnSettings): string =>
	JSON.stringify({
		...s,
		contextThreshold: null,
		contextNudge: null,
		contextLimits: null,
		injectClaudePlugin: null,
		injectOpencodeConfig: null,
		injectHermesConfig: null,
		toolGroups: null,
	});

const otherSections = (s: SpawnSettings): string =>
	JSON.stringify([
		s.contextThreshold ?? null,
		s.contextNudge ?? null,
		s.contextLimits ?? null,
		instantFingerprint(s),
	]);

const onlyOtherSectionsChanged = (a: SpawnSettings, b: SpawnSettings): boolean =>
	otherSections(a) !== otherSections(b) && withoutOtherSections(a) === withoutOtherSections(b);

export const useEnvDraft = ({
	settings,
	onSave,
	onDirtyChange,
}: {
	settings: SpawnSettings | null;
	onSave: (next: SpawnSettings) => Promise<void>;
	onDirtyChange: (dirty: boolean) => void;
}) => {
	const [draft, setDraft] = useState<SpawnSettings | null>(settings);
	const [preview, setPreview] = useState<EnvPreview | null>(null);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	// Bumped whenever the draft is replaced: the list cards key on it, so their
	// open entry (an index) does not carry over to other rows.
	const [generation, setGeneration] = useState(0);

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
					? copyInstant(settings, {
							...d,
							contextThreshold: settings.contextThreshold ?? null,
							...(settings.contextNudge ? { contextNudge: settings.contextNudge } : {}),
							contextLimits: settings.contextLimits ?? null,
						})
					: d,
			);
			return;
		}
		baseActive.current = storeActive;
		renames.current = {};
		setDraft(withStoreActive(settings));
		setGeneration((n) => n + 1);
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
	// The instant switches (#1040) are not this draft's: they never count.
	const dirty = draft !== null && baseline !== null && draftDiffers(draft, baseline);

	// Tell the dialog, so it can guard Escape and lock the host selector.
	useEffect(() => {
		onDirtyChange(dirty);
	}, [dirty, onDirtyChange]);
	useEffect(() => () => onDirtyChange(false), [onDirtyChange]);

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
				// The instant switches come from the file as it is now, never the
				// draft's copy, so this save cannot revert one made elsewhere.
				const fresh = await call<SpawnSettingsPayload>("spawn_settings_load");
				const wanted =
					activeOnSave(
						draft.activeEnvProfile,
						baseActive.current,
						remote ? baseActive.current : envProfileState().active,
						renames.current,
					)?.trim() ?? null;
				await onSave({
					...copyInstant(fresh.settings, normalized),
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

	return {
		draft,
		setDraft,
		preview,
		busy,
		error,
		dirty,
		invalid: draft !== null && validateProfiles(draft.envProfiles ?? []) !== null,
		save,
		reprobe,
		generation,
		discard: () => {
			setDraft(withStoreActive(settings));
			setGeneration((n) => n + 1);
		},
		onRename: (from: string, to: string) => {
			renames.current = recordRename(renames.current, from, to);
		},
		onDelete: (name: string) => {
			renames.current = dropRename(renames.current, name);
		},
	};
};

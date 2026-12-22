// Settings > Environment (issues #72, #3, #1, #1040): the cards and the one
// Save / Discard bar over a single draft (settings/useEnvDraft.ts).
//
// The problem this exists to solve is not really "PATH is wrong" — it
// is that the resolved harness environment was observable NOWHERE. Hence
// the Preview card, built by the same Rust that builds a real child's
// environment, next to the knobs that change it.

import type { ReactNode } from "react";
import { EnvProfilesCard } from "./settings/EnvProfilesCard.tsx";
import { EnvSaveBar } from "./settings/EnvSaveBar.tsx";
import { EnvShellCard } from "./settings/EnvShellCard.tsx";
import { EnvVarsCard } from "./settings/EnvVarsCard.tsx";
import { useEnvDraft } from "./settings/useEnvDraft.ts";
import { EnvPreviewSection } from "./spawnEnv/EnvPreviewSection.tsx";
import type { SpawnSettings } from "./types.ts";
import "./settings/EnvironmentPage.css";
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
	/** Cards that save on their own, shown above the Save bar. */
	children?: ReactNode;
}

export const SpawnEnvPanel = ({
	settings,
	degraded,
	settingsPath,
	onSave,
	onDirtyChange,
	children,
}: SpawnEnvPanelProps) => {
	const env = useEnvDraft({ settings, onSave, onDirtyChange });
	const { draft, setDraft, preview } = env;

	if (!draft) {
		return (
			<>
				<div className="sk-help">Loading environment settings…</div>
				{children}
			</>
		);
	}

	// Windows has no login shell to ask, so the capture controls do
	// nothing there and the shell setting only feeds new Shell harnesses.
	const canProbe = preview?.probe.state !== "not_applicable";

	return (
		<div className="sk-env">
			{degraded && <div className="sk-env-banner sk-env-err">{degraded}</div>}
			{env.error && <div className="sk-env-banner sk-env-err">{env.error}</div>}

			<EnvShellCard draft={draft} setDraft={setDraft} preview={preview} canProbe={canProbe} />
			<EnvProfilesCard
				key={`profiles-${env.generation}`}
				draft={draft}
				setDraft={setDraft}
				onRename={env.onRename}
				onDelete={env.onDelete}
			/>
			<EnvVarsCard key={`vars-${env.generation}`} draft={draft} setDraft={setDraft} />
			<EnvPreviewSection preview={preview} busy={env.busy} onReprobe={() => void env.reprobe()} />
			{children}
			<div className="sk-help sk-env-file">{settingsPath}</div>
			<EnvSaveBar
				dirty={env.dirty}
				busy={env.busy}
				invalid={env.invalid}
				onSave={() => void env.save()}
				onDiscard={env.discard}
			/>
		</div>
	);
};

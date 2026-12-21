// Settings → Claude Code update notice (#491).

import type { VersionNoticeMode } from "./claudeVersion.ts";
import { SettingsCard, SettingsRow } from "./settings/SettingsRows.tsx";
import "./settings/SettingsControls.css";

const OPTIONS: { mode: VersionNoticeMode; label: string }[] = [
	{ mode: "off", label: "Off" },
	{ mode: "badge", label: "Badge" },
	{ mode: "auto", label: "Auto-restart" },
];

export const VersionNoticeSettings = ({
	mode,
	onChange,
}: {
	mode: VersionNoticeMode;
	onChange: (mode: VersionNoticeMode) => void;
}) => (
	<SettingsCard heading="Claude Code updates">
		<SettingsRow
			labelId="sk-version-notice-label"
			label="On a newer version"
			help="What to do when a newer Claude Code is installed while a harness runs."
			control={
				<div className="set-seg" role="group" aria-labelledby="sk-version-notice-label">
					{OPTIONS.map((o) => (
						<button
							key={o.mode}
							type="button"
							aria-pressed={mode === o.mode}
							onClick={() => onChange(o.mode)}
						>
							{o.label}
						</button>
					))}
				</div>
			}
		/>
	</SettingsCard>
);

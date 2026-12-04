// The Source / Split / Preview switch above a Markdown buffer (#861).

import { MD_VIEW_MODES, type MdViewMode } from "./mdModes.ts";
import "./MdModeSwitch.css";

const LABELS: Record<MdViewMode, string> = {
	source: "Source",
	split: "Split",
	preview: "Preview",
};

export const MdModeSwitch = ({
	mode,
	onChange,
}: {
	mode: MdViewMode;
	onChange: (m: MdViewMode) => void;
}) => (
	<div className="md-toolbar">
		<div className="md-seg" role="group" aria-label="Markdown view">
			{MD_VIEW_MODES.map((m) => (
				<button
					key={m}
					type="button"
					className={`sk-btn ghost ${m === mode ? "on" : ""}`}
					aria-pressed={m === mode}
					onClick={() => onChange(m)}
				>
					{LABELS[m]}
				</button>
			))}
		</div>
	</div>
);

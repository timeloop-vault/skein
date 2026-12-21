// The Environment page's one Save / Discard bar (#1040). It stays at the foot
// of the page; "Unsaved changes" shows only while the draft differs.

export const EnvSaveBar = ({
	dirty,
	busy,
	invalid,
	onSave,
	onDiscard,
}: {
	dirty: boolean;
	busy: boolean;
	/** The profiles do not validate: Save is off until they do. */
	invalid: boolean;
	onSave: () => void;
	onDiscard: () => void;
}) => (
	<div className={dirty ? "set-env-bar dirty" : "set-env-bar"}>
		<span className="set-env-bar-text" role="status">
			{dirty ? "Unsaved changes" : ""}
		</span>
		<span className="set-env-bar-buttons">
			<button type="button" className="sk-btn" onClick={onDiscard} disabled={!dirty || busy}>
				Discard
			</button>
			<button
				type="button"
				className="sk-btn primary"
				onClick={onSave}
				disabled={!dirty || busy || invalid}
			>
				{busy ? "Saving…" : "Save"}
			</button>
		</span>
	</div>
);

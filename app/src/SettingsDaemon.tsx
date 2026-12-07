// Settings → Background daemon (#800): whether quitting Skein also stops
// the daemon and the harnesses it keeps running.

import "./Settings.css";

export const DaemonSettings = ({
	stopOnQuit,
	onChange,
}: {
	stopOnQuit: boolean;
	onChange: (v: boolean) => void;
}) => (
	<div className="sk-field">
		<label>Background daemon</label>
		<div className="sk-toggles">
			<label className="sk-toggle">
				<input type="checkbox" checked={stopOnQuit} onChange={(e) => onChange(e.target.checked)} />
				<span className="sk-toggle-label">
					<span className="sk-toggle-title">Stop the daemon when I quit Skein</span>
					<span className="sk-toggle-sub">
						By default your harnesses keep running in the background after you quit, and are still
						there when you open Skein again (the tray icon shows the daemon). Turn this on to end
						them with the app.
					</span>
				</span>
			</label>
		</div>
	</div>
);

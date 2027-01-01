import type { DaemonId } from "../daemonKeys.ts";
import { noRootHint, optionText } from "./hostChoice.ts";
import type { HostOption } from "./hostOptions.ts";

// The New room dialog's Host field (#990). Shown by the dialog only when a
// paired host is enabled, or the chosen host has gone away.

const GONE = "";

export const NewRoomHostField = ({
	options,
	target,
	problem,
	onPick,
}: {
	options: HostOption[];
	target: DaemonId | null;
	/** Why the chosen target cannot take a room, shown beside the picker. */
	problem: string | null;
	onPick: (daemon: DaemonId) => void;
}) => {
	const known = options.some((o) => o.daemon === target);
	const hint = problem ? null : noRootHint(options);
	return (
		<div className="sk-field">
			<label htmlFor="sk-host">Host</label>
			<select
				id="sk-host"
				className="sk-select"
				value={known && target !== null ? target : GONE}
				onChange={(e) => {
					if (e.target.value !== GONE) onPick(e.target.value as DaemonId);
				}}
			>
				{!known && (
					<option value={GONE} disabled>
						(unavailable host)
					</option>
				)}
				{options.map((o) => (
					<option key={o.daemon} value={o.daemon} disabled={o.disabled}>
						{optionText(o)}
					</option>
				))}
			</select>
			{hint && <div className="sk-help">{hint}</div>}
			{problem && (
				<div style={{ fontFamily: "var(--sk-mono)", fontSize: 10.5, color: "var(--err)" }}>
					{problem}
				</div>
			)}
		</div>
	);
};

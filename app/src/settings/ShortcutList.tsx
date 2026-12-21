// Read-only list of the app's keyboard shortcuts (#1037). Rendered from the
// BINDINGS table through shortcutListForDisplay; nothing here edits a binding.

import { shortcutListForDisplay } from "../shortcuts.ts";
import { SettingsCard } from "./SettingsRows.tsx";
import "./ShortcutList.css";

export const ShortcutList = () => (
	<SettingsCard heading="Shortcuts">
		<table className="set-shortcuts">
			<tbody>
				{shortcutListForDisplay().map((s) => (
					<tr key={`${s.action}:${s.chord}`}>
						<td className="set-shortcut-label">{s.label}</td>
						<td className="set-shortcut-chord">{s.chord}</td>
					</tr>
				))}
			</tbody>
		</table>
		<p className="set-shortcuts-note">Shortcuts are fixed; this list is for reference.</p>
	</SettingsCard>
);

// The Settings dialog's left column (#1036): the two page groups from the
// registry, and the host selector at the head of the daemon group.

import { SettingsHostSelect } from "../hosts/SettingsHostSelect.tsx";
import type { HostView } from "../hosts/types.ts";
import {
	pagesInGroup,
	SETTINGS_GROUP_HINT,
	SETTINGS_GROUP_LABEL,
	type SettingsGroup,
	type SettingsPageId,
} from "./pages.ts";

const GROUPS: readonly SettingsGroup[] = ["app", "daemon"];

export const SettingsSectionList = ({
	page,
	onPage,
	hosts,
	withSelect,
	target,
	onTarget,
	locked,
}: {
	page: SettingsPageId;
	onPage: (id: SettingsPageId) => void;
	hosts: readonly HostView[];
	withSelect: boolean;
	target: string | null;
	onTarget: (id: string | null) => void;
	/** Unsaved environment edits: the host selector cannot switch. */
	locked: boolean;
}) => (
	<nav className="sk-settings-nav" aria-label="Settings sections">
		{GROUPS.map((group) => (
			<div className="sk-settings-nav-group" key={group}>
				<div className="sk-settings-nav-heading">{SETTINGS_GROUP_LABEL[group]}</div>
				<div className="sk-settings-nav-hint">{SETTINGS_GROUP_HINT[group]}</div>
				{group === "daemon" && withSelect && (
					<SettingsHostSelect
						hosts={hosts}
						selected={target}
						onSelect={onTarget}
						lockedReason={locked ? "Save or discard your changes to switch." : null}
					/>
				)}
				{pagesInGroup(group).map((p) => (
					<button
						type="button"
						key={p.id}
						className={`sk-settings-nav-item${p.id === page ? " active" : ""}`}
						aria-current={p.id === page ? "page" : undefined}
						onClick={() => onPage(p.id)}
					>
						{p.label}
						{p.id === "environment" && locked && (
							<span className="sk-settings-nav-dot" role="img" aria-label="unsaved changes" />
						)}
					</button>
				))}
			</div>
		))}
	</nav>
);

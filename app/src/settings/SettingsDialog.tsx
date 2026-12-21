// The Settings dialog (#1036, epic #1035): a section list on the left, one
// page on the right. Replaces SettingsModal's single scrolling column.
//
// Every page the user has opened stays mounted (hidden), so a draft survives a
// page switch until the dialog closes. An outside click does not close it. The
// environment panel is the only save-required form: its first dismissal warns
// and jumps to its page, a second one discards.

import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useHosts } from "../hosts/useHosts.ts";
import { useFocusRestore } from "../useFocusRestore.ts";
import { DaemonTargetContext, useDaemonTarget } from "./daemonTarget.tsx";
import type { SettingsDialogProps } from "./dialogProps.ts";
import { initialSettingsPage } from "./initialPage.ts";
import { PAGE_RENDERERS } from "./pageComponents.tsx";
import { pageNeedsDaemon, SETTINGS_PAGES, type SettingsPageId } from "./pages.ts";
import { SettingsSectionList } from "./SettingsSectionList.tsx";
import "../Settings.css";
import "../modal.css";
import "../SpawnEnvPanel.css";
import "../hosts/SettingsHosts.css";
import "../hosts/SettingsHostSelect.css";
import "./SettingsDialog.css";

export const SettingsDialog = (props: SettingsDialogProps) => {
	const { onClose, initialPage } = props;
	useFocusRestore();
	const titleId = useId();
	const hostsApi = useHosts();
	const target = useDaemonTarget(hostsApi.hosts, {
		spawnSettings: props.spawnSettings,
		spawnDegraded: props.spawnDegraded,
		spawnSettingsPath: props.spawnSettingsPath,
		onSpawnSettings: props.onSpawnSettings,
		defaultAgents: props.defaultAgents,
		onDefaultAgent: props.onDefaultAgent,
		agentCwd: props.agentCwd,
	});
	const [page, setPageState] = useState<SettingsPageId>(() => initialSettingsPage(initialPage));
	const [visited, setVisited] = useState<ReadonlySet<SettingsPageId>>(() => new Set([page]));
	const setPage = useCallback((id: SettingsPageId) => {
		setPageState(id);
		setVisited((v) => (v.has(id) ? v : new Set(v).add(id)));
	}, []);

	// #1041: report the shown page; a changed request seq switches page.
	const { pageRequest, onPageChange } = props;
	useEffect(() => onPageChange?.(page), [page, onPageChange]);
	const seenSeq = useRef(pageRequest?.seq);
	useEffect(() => {
		if (pageRequest && pageRequest.seq !== seenSeq.current) {
			seenSeq.current = pageRequest.seq;
			setPage(pageRequest.page);
		}
	}, [pageRequest, setPage]);

	const { envDirty } = target;
	const [envWarned, setEnvWarned] = useState(false);
	useEffect(() => {
		if (!envDirty) setEnvWarned(false);
	}, [envDirty]);
	// First dismissal with unsaved environment edits warns (and shows the
	// warning); a second one discards, so the dialog never becomes a trap.
	const closeGuarded = useCallback(() => {
		if (envDirty && !envWarned) {
			setEnvWarned(true);
			setPage("environment");
			return;
		}
		onClose();
	}, [envDirty, envWarned, onClose, setPage]);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") {
				e.preventDefault();
				closeGuarded();
			}
		};
		window.addEventListener("keydown", onKey);
		return () => window.removeEventListener("keydown", onKey);
	}, [closeGuarded]);

	const envBanner = envWarned && (
		<div className="sk-env-banner sk-env-warn">
			You have unsaved environment changes. Save or discard them, or press Escape again to close
			anyway.
		</div>
	);

	return (
		<div className="sk-modal-bg">
			<div
				className="sk-modal sk-settings-dialog"
				role="dialog"
				aria-modal="true"
				aria-labelledby={titleId}
			>
				<div className="sk-settings-head">
					<h2 id={titleId}>Settings</h2>
					<button
						type="button"
						className="sk-settings-close"
						aria-label="Close settings"
						onClick={closeGuarded}
					>
						×
					</button>
				</div>
				<div className="sk-settings-main">
					<SettingsSectionList
						page={page}
						onPage={setPage}
						hosts={hostsApi.hosts}
						withSelect={target.withSelect}
						target={target.target}
						onTarget={target.setSelected}
						locked={envDirty}
					/>
					<div className="sk-settings-page-area">
						{SETTINGS_PAGES.filter((p) => visited.has(p.id)).map((p) => {
							const daemon = pageNeedsDaemon(p.id);
							const body = PAGE_RENDERERS[p.id]({ props, hostsApi, envBanner });
							return (
								<section key={p.id} className="sk-settings-page" hidden={p.id !== page}>
									<div className="sk-settings-page-head">
										<h3>{p.label}</h3>
										{daemon && target.withSelect && (
											<span className="sk-settings-host-chip">{target.value.targetName}</span>
										)}
									</div>
									{daemon ? (
										<DaemonTargetContext.Provider value={target.value}>
											{body}
										</DaemonTargetContext.Provider>
									) : (
										body
									)}
								</section>
							);
						})}
					</div>
				</div>
			</div>
		</div>
	);
};

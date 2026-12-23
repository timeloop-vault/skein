// The harness tab row's Actions ▾ button (#355 step 2), beside `+
// harness` in HarnessColumn.tsx. Lists the non-review nudges
// (`nudgeRegistry.ts`'s "actions" scope — #358's worktree sweep is the
// first), the room's own repo skills (#359 — `repoSkills.ts`), and
// pastes the chosen one into the room's ACTIVE harness, through the
// same `harnessInput.ts` seam #238's Nudge button uses.
//
// Thin on purpose: `actionsButtonState` (harnessActionsMenu.ts) is the
// pure "what should this button show" logic; this component only wires
// it to the live stores (activity, registration, overrides), the
// `.claude/skills` load, and the menu's open/close chrome.

import { invoke } from "@tauri-apps/api/core";
import { Fragment, useEffect, useRef, useState } from "react";
import type { VersionNoticeMode } from "./claudeVersion.ts";
import { useVersionNotice } from "./claudeVersionStore.ts";
import { restartMenuLabel } from "./claudeVersionText.ts";
import { useCustomNudges } from "./customNudgeStore.ts";
import { customNudgeDefs } from "./customNudges.ts";
import { asDaemonId, daemonOfHarness, type HarnessKey, harnessKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { EnvProfileMenuSection } from "./EnvProfileMenuSection.tsx";
import { staleLine } from "./envProfileMenu.ts";
import { useEnvProfiles } from "./envProfileStore.ts";
import { type ActionsError, errorAfterResult, visibleError } from "./harnessActionsError.ts";
import { type ActionsMenuItem, actionsButtonState } from "./harnessActionsMenu.ts";
import { useHarnessActivity } from "./harnessActivity.ts";
import { type GateResult, harnessInput, sendPrompt } from "./harnessInput.ts";
import { canReattachTelemetry } from "./harnessLaunch.ts";
import { canRestart } from "./harnessRestart.ts";
import { useMailHold } from "./mailHold.ts";
import { actionNudges } from "./nudgeRegistry.ts";
import { useNudgeOverrides } from "./nudgeStore.ts";
import { loadRepoSkills, type RepoSkill } from "./repoSkills.ts";
import { effectiveProfile, useSpawnedProfile } from "./spawnedEnvProfile.ts";
import type { Harness } from "./types.ts";
import { useSendGateHint } from "./useSendGateHint.ts";
import "./HarnessActionsMenu.css";

interface TextDto {
	content: string;
}

// The hooks below take a key; with no active harness they read this one, which no record has.
const NO_HARNESS = harnessKey(asDaemonId("none"), "none");

export const HarnessActionsMenu = ({
	activeHarness,
	cwd,
	onEnvProfileChange,
	onReattachTelemetry,
	onRestart,
	versionMode,
}: {
	// #615: set (name) or clear (undefined) this harness's env profile
	// override. Takes effect at the next spawn; the menu stays open so
	// Restart is right below.
	onEnvProfileChange: (harness: HarnessKey, name: string | undefined) => void;
	activeHarness: Harness | undefined;
	cwd: string | undefined;
	// #490: re-checks its own gate against live state and refuses with a
	// reason, so a stale enabled item is harmless.
	onRestart: (harness: HarnessKey) => Promise<GateResult>;
	// #491: with a notice showing, Restart is worded as the update.
	versionMode: VersionNoticeMode;
	// #410: manual recovery for a Claude harness whose Rust-side JSONL
	// tail died — only ever called for a harness that passes
	// `hasClaudeTranscriptTail` below, same as the automatic attach in
	// `useTerminalSpawn.ts`.
	onReattachTelemetry: (harness: HarnessKey) => void;
}) => {
	const [open, setOpen] = useState(false);
	const [error, setError] = useState<ActionsError | undefined>(undefined);
	const [skills, setSkills] = useState<readonly RepoSkill[]>([]);
	const skillsSeq = useRef(0);
	const rootRef = useRef<HTMLDivElement | null>(null);

	const activity = useHarnessActivity(activeHarness?.key ?? null);
	// A display hint for the disabled-item tooltips only (the daemon decides
	// at send time, #733); asked only while the menu is open.
	const sendHint = useSendGateHint(activeHarness?.key ?? null, open);
	const versionNotice = useVersionNotice(activeHarness?.key ?? NO_HARNESS).notice;
	const mailHeld = useMailHold(activeHarness?.key ?? NO_HARNESS).held;
	// The composer draft has no change subscription (only "cleared"), so
	// while the menu is open re-render on a short tick to keep the restart
	// gate's draft check live. Closed menu = no ticking.
	const [, setTick] = useState(0);
	useEffect(() => {
		if (!open) return undefined;
		const t = setInterval(() => setTick((n) => n + 1), 400);
		return () => clearInterval(t);
	}, [open]);
	const overrides = useNudgeOverrides();
	const customNudges = useCustomNudges();
	const envProfiles = useEnvProfiles();
	const spawnedEnv = useSpawnedProfile(activeHarness?.key ?? NO_HARNESS);
	const capabilities = activeHarness ? HARNESS_KINDS[activeHarness.kind].capabilities : null;
	const skillInvocation = activeHarness ? HARNESS_KINDS[activeHarness.kind].skillInvocation : null;
	const skillsHarness = activeHarness?.key;

	// Reload the room's repo skills fresh every time the menu opens — no
	// caching, since a skill directory can appear or change between
	// opens. A sequence guard means a slow load for an earlier
	// cwd/kind can't clobber a newer one that already resolved. Skipped
	// entirely (and reset to empty) when there's no cwd yet or the
	// active kind has no slash convention at all.
	useEffect(() => {
		if (!open) return;
		const seq = ++skillsSeq.current;
		if (!cwd || skillInvocation === null || !skillsHarness) {
			setSkills([]);
			return;
		}
		// The skills are files in the harness's room: its own daemon reads them (#986).
		const daemon = daemonOfHarness(skillsHarness);
		loadRepoSkills(cwd, {
			listDir: (path) => invoke("list_dir", { daemon, path }),
			readFile: async (path) => (await invoke<TextDto>("read_file_text", { daemon, path })).content,
		}).then((loaded) => {
			if (seq === skillsSeq.current) setSkills(loaded);
		});
	}, [open, cwd, skillInvocation, skillsHarness]);

	// Close on outside click / Escape, same affordance as any other
	// lightweight popover in this app.
	useEffect(() => {
		if (!open) return undefined;
		const onPointerDown = (e: MouseEvent) => {
			if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
		};
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") setOpen(false);
		};
		document.addEventListener("mousedown", onPointerDown);
		document.addEventListener("keydown", onKey);
		return () => {
			document.removeEventListener("mousedown", onPointerDown);
			document.removeEventListener("keydown", onKey);
		};
	}, [open]);

	// No terminal at all (e.g. `files`) — same rule the #238 Nudge
	// button uses: hidden entirely, not disabled-and-unexplained.
	if (!capabilities?.pty) return null;

	const state = actionsButtonState(
		true,
		[...actionNudges(), ...customNudgeDefs(customNudges)],
		overrides,
		(body) => (activeHarness ? sendHint(body) : { ok: false, reason: "no active harness" }),
		skills,
		skillInvocation,
		activeHarness && capabilities.pty && capabilities.resume
			? canRestart({
					kind: activeHarness.kind,
					capabilities,
					phase: activity?.phase ?? null,
					mailHeld,
					draft: harnessInput.draft(activeHarness.key),
				})
			: undefined,
	);

	const onRestartClick = async () => {
		if (!activeHarness) return;
		const { key } = activeHarness;
		setOpen(false);
		const result = await onRestart(key);
		setError((current) => errorAfterResult(current, key, result));
	};

	const onChoose = (item: ActionsMenuItem) => {
		if (!activeHarness || !item.gate.ok) return;
		const { key } = activeHarness;
		void sendPrompt(key, item.body).then((result) => {
			setError((current) => errorAfterResult(current, key, result));
		});
		setOpen(false);
	};

	// #410: independent of the nudge/skill items above — this doesn't
	// send a prompt, it calls Rust directly, so it carries no
	// send gate of its own. Shown only for the
	// harnesses `attachClaudeEvents` would ever attach to.
	const canReattach = Boolean(activeHarness && canReattachTelemetry(activeHarness));
	const hasProfiles = envProfiles.names.length > 0 || activeHarness?.envProfile !== undefined;
	const staleNote =
		activeHarness && envProfiles.loaded
			? staleLine(
					spawnedEnv,
					effectiveProfile(activeHarness.envProfile, envProfiles.active, envProfiles.names),
				)
			: null;
	const onReattach = () => {
		if (!activeHarness) return;
		onReattachTelemetry(activeHarness.key);
		setOpen(false);
	};

	const shownError = visibleError(error, activeHarness?.key, open);

	return (
		<div className="sk-harness-actions" ref={rootRef}>
			<button
				type="button"
				className="sk-harness-actions-btn"
				disabled={state.kind === "disabled" && !canReattach && !hasProfiles}
				title={state.kind === "disabled" && !canReattach && !hasProfiles ? state.reason : undefined}
				onClick={() => {
					if (!open) setError(undefined);
					setOpen(!open);
				}}
			>
				Actions ▾
			</button>
			{open && (state.kind === "menu" || canReattach || hasProfiles) && (
				<div className="sk-harness-actions-menu">
					{state.kind === "menu" &&
						state.items.map((item, i) => (
							<Fragment key={item.id}>
								{item.source === "skill" && state.items[i - 1]?.source !== "skill" && (
									<div className="sk-harness-actions-divider">Repo skills</div>
								)}
								<button
									type="button"
									className="sk-harness-actions-item"
									disabled={!item.gate.ok}
									title={item.gate.ok ? item.title : item.gate.reason}
									onClick={() => onChoose(item)}
								>
									{item.label}
								</button>
							</Fragment>
						))}
					{hasProfiles && activeHarness && (
						<EnvProfileMenuSection
							harness={activeHarness}
							active={envProfiles.active}
							names={envProfiles.names}
							onChoose={(name) => onEnvProfileChange(activeHarness.key, name)}
						/>
					)}
					{state.kind === "menu" && state.restart && (
						<>
							{(state.items.length > 0 || canReattach || hasProfiles) && (
								<div className="sk-harness-actions-divider" />
							)}
							{staleNote && <div className="sk-harness-actions-note">{staleNote}</div>}
							<button
								type="button"
								className="sk-harness-actions-item"
								disabled={!state.restart.gate.ok}
								title={
									state.restart.gate.ok
										? "Kill and respawn this harness, resuming its conversation"
										: state.restart.gate.reason
								}
								onClick={() => void onRestartClick()}
							>
								{restartMenuLabel(versionMode !== "off" ? versionNotice : null)}
							</button>
						</>
					)}
					{canReattach && (
						<>
							{state.kind === "menu" && state.items.length > 0 && (
								<div className="sk-harness-actions-divider">Telemetry</div>
							)}
							<button
								type="button"
								className="sk-harness-actions-item"
								title="Re-attach the Claude transcript tail if it died"
								onClick={onReattach}
							>
								Reattach telemetry
							</button>
						</>
					)}
				</div>
			)}
			{shownError && (
				<div className="sk-harness-actions-error">
					<span title={shownError}>{shownError}</span>
					<button
						type="button"
						className="sk-harness-actions-dismiss"
						aria-label="Dismiss"
						onClick={() => setError(undefined)}
					>
						×
					</button>
				</div>
			)}
		</div>
	);
};

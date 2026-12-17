import type { VersionNoticeMode } from "./claudeVersion.ts";
import { claudeVersionStore, useVersionNotice } from "./claudeVersionStore.ts";
import { HarnessTab } from "./components.tsx";
import type { HarnessKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import { harnessDisplayStatus, useHarnessActivity } from "./harnessActivity.ts";
import { agentLabel, useObservedAgent } from "./harnessAgent.ts";
import type { GateResult } from "./harnessInputGate.ts";

// HarnessTab wrapper that subscribes to the activity store (epic #50) and
// the Claude Code update notice (#491); split out of HarnessColumn.tsx.

export const LiveHarnessTab = ({
	versionMode,
	onVersionRestart,
	...props
}: Parameters<typeof HarnessTab>[0] & {
	// #491: this kind's update-notice mode, and the in-place restart (#490).
	versionMode: VersionNoticeMode;
	onVersionRestart: (harnessId: HarnessKey) => Promise<GateResult>;
}) => {
	const activity = useHarnessActivity(props.h.key);
	const agent = agentLabel(props.h, useObservedAgent(props.h.key));
	const { notice, refusal } = useVersionNotice(props.h.key);
	const update =
		versionMode !== "off" && notice
			? {
					notice,
					refusal,
					onRestart: () => {
						// Keep a refusal's reason for the tooltip and popover.
						void onVersionRestart(props.h.key).then((res) =>
							claudeVersionStore.setRefusal(props.h.key, res.ok ? null : res.reason),
						);
					},
				}
			: undefined;
	// Apply the acknowledged-downgrade: a waiting harness with no
	// pending notifications has already been seen, so render it as
	// idle (grey) instead of waiting (blue pulse). The phase in
	// the store stays `waiting` — only the visual indicator
	// collapses. No activity at all reads idle, never the persisted
	// status (#421).
	const { status } = harnessDisplayStatus(
		HARNESS_KINDS[props.h.kind].capabilities.pty,
		activity,
		props.h.pendingNotifications ?? 0,
	);
	return <HarnessTab {...props} agent={agent} update={update} h={{ ...props.h, status }} />;
};

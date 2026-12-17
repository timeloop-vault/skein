import type { HarnessKey, RoomKey } from "./daemonKeys.ts";
import { HARNESS_KINDS } from "./data.tsx";
import type { AgentLabel } from "./harnessAgent.ts";
import type { HarnessKind, Status } from "./types.ts";
import "./components.css";

// #68: size is owned by CSS (density --chip / --dot tokens + context
// overrides in components.css), not per-call-site numbers.
// #132: data-kind / data-status feed the shared hover popover
// (statusPopover.ts), which replaces the native title= (slow, unstyled,
// and it couldn't show state). aria-label keeps the info available to
// screen readers.
export const HChip = ({
	kind,
	harnessId,
	harnessKey,
	agent,
	version,
	mailCount,
	mailFromRoomNames,
	versionUpdate,
}: {
	kind: HarnessKind | null;
	harnessId?: string;
	/** The same harness as a mirror key (#986), for the popover's phase reads. */
	harnessKey?: HarnessKey;
	/** #248: the harness's agent label, for the popover. Omitted where the
	 *  chip is a kind rather than one harness (pickers, room-tab row). */
	agent?: AgentLabel | null | undefined;
	/** #675: "opencode 1.19.5", for the popover's version segment. */
	version?: string | null | undefined;
	/** #329: this harness's unread-mail count/senders, for the hover
	 *  popover's mail segment. The chip is the one element every trigger
	 *  in the row (chip, dot, the ✉ marker itself) can find, so it's the
	 *  carrier — `statusPopover.ts` has no React access to `mailStore`.
	 *  Omitted (no attribute) when there's no mail to show. */
	mailCount?: number;
	mailFromRoomNames?: readonly string[];
	/** #491: the Claude Code update text (and a refused restart's reason)
	 *  for the popover's `update` segment, carried here for the same
	 *  reason as the mail attributes. Omitted when there is no notice. */
	versionUpdate?: { text: string; refusal: string | null } | undefined;
}) => {
	// #538: null = a departed harness of unknown kind; neutral, not a kind.
	if (kind === null) {
		return (
			<span
				className="h-chip h-unknown"
				data-harness-id={harnessId}
				data-harness-key={harnessKey}
				role="group"
				aria-label="unknown harness"
				title="unknown harness"
			>
				?
			</span>
		);
	}
	const k = HARNESS_KINDS[kind];
	// #141: harnessId lets the popover read this harness's OWN live state
	// (so a room-tab summary chip shows its real state, not the room
	// aggregate). Omitted where there's no single harness behind the chip.
	return (
		<span
			className={`h-chip ${k.chip}`}
			data-kind={kind}
			data-harness-id={harnessId}
			data-harness-key={harnessKey}
			data-agent-key={agent?.key}
			data-agent-value={agent?.value}
			data-opencode-version={version ?? undefined}
			data-mail-count={mailCount && mailCount > 0 ? mailCount : undefined}
			data-mail-from={
				mailCount && mailCount > 0 ? JSON.stringify(mailFromRoomNames ?? []) : undefined
			}
			data-version-notice={versionUpdate?.text}
			role="group"
			aria-label={k.name}
		>
			{k.label}
		</span>
	);
};

export const StatusDot = ({
	status,
	roomKeys,
	aggName,
}: {
	status: Status;
	/** #331: room keys this dot aggregates over, so the hover popover can
	 *  build a per-harness breakdown instead of the plain one-line
	 *  summary. A room tab passes its own key; a group tab passes
	 *  every member room's key. Omitted for a harness-tab/chip dot, which
	 *  keeps today's one-line popover (statusPopover.ts branches on
	 *  whether this is present). */
	roomKeys?: readonly RoomKey[];
	/** #331: the name to head the breakdown popover with — the room's
	 *  own name, or the group's display name. Meaningless without
	 *  `roomKeys`. */
	aggName?: string;
}) => (
	<span
		className={`tab-status st-${status}`}
		data-status={status}
		data-room-keys={roomKeys?.join(" ")}
		data-agg-name={aggName}
		role="img"
		aria-label={status}
	/>
);

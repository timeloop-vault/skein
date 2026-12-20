// The right pane's tab strip — Live Context and Review (#212).
//
// The right pane held exactly one thing (the Live Context card stack)
// until the review surface needed somewhere to live. A harness tab was
// the obvious home and the wrong one: harnesses are many-per-room by
// construction, and a review is one per room. A right-pane tab keeps it
// singular, keeps the agent's terminal visible beside it — which is the
// point of reviewing in the room at all — and lets the `Splitter` the
// pane already sits in do the width negotiation: drag it wide to read a
// diff, drag it back when you are done.
//
// Both panes stay mounted and are hidden with `display:none`, exactly
// as rooms and harnesses are, so switching tabs never costs a re-fetch
// or loses the Activity feed's scroll position.
//
// This is deliberately a small, named seam. When panes become movable
// (the eventual answer, since no one arrangement suits everyone), the
// thing that needs a stable identity per pane is this list.

import { memo, useCallback, useMemo } from "react";
import { daemonOfRoom, type HarnessKey, type RoomKey } from "./daemonKeys.ts";
import { effectiveRightPaneTab, shownDesignHarness } from "./designDock.ts";
import { pickDesignHarness } from "./designFocus.ts";
import type { HarnessKindOf } from "./harnessAttribution.ts";
import { makeHarnessKindOf } from "./liveContext/harnessLookups.ts";
import { LiveContext } from "./liveContext/index.ts";
import { useRoomActions } from "./liveContext/store.ts";
import { RightPaneDesign, type RightPaneDesignProps } from "./RightPaneDesign.tsx";
import type { ReviewThread } from "./review/api.ts";
import { ReviewPane } from "./review/ReviewPane.tsx";
import type { DesignLink } from "./review/Thread.tsx";
import type { Harness } from "./types.ts";
import "./rightPane.css";
import "./diffBody.css";

export type RightPaneTab = "context" | "review" | "design";

const TABS: Array<{ id: RightPaneTab; label: string; title: string }> = [
	{ id: "context", label: "Live Context", title: "what the agents are doing right now" },
	{ id: "review", label: "Review", title: "review this branch — diff and comments" },
	{ id: "design", label: "Design", title: "docked design preview" },
];

const RightPaneImpl = ({
	design,
	room,
	cwd,
	harnesses,
	activeHarness,
	visible,
	gated,
	showTurnCosts,
	onToggleTurnCosts,
	onBranchChange,
	tab: storedTab,
	onTabChange,
	onShowInDesign,
}: {
	/** #551: the room's docked design harnesses and their handlers. */
	design: Omit<RightPaneDesignProps, "visible" | "shown"> & { pick: HarnessKey | undefined };
	/** #434: point a design harness at `entry` (when `setEntry`), switch
	 *  to it and focus the element thread. */
	onShowInDesign: (
		pick: { harnessId: HarnessKey; setEntry: boolean },
		entry: string,
		threadId: string,
	) => void;
	room: RoomKey;
	cwd: string;
	harnesses: Harness[];
	// The room's currently active/focused harness — the #238 nudge
	// target. `undefined` for a room with no harnesses at all.
	activeHarness: Harness | undefined;
	visible: boolean;
	// Missing-folder / repo-mismatch card showing: pauses review discovery.
	gated: boolean;
	showTurnCosts: boolean;
	onToggleTurnCosts: () => void;
	onBranchChange?: ((room: RoomKey, branch: string | null) => void) | undefined;
	tab: RightPaneTab;
	onTabChange: (tab: RightPaneTab) => void;
}) => {
	// The review pane needs the room's action rows for per-hunk harness
	// attribution (D4). This is a second, independent subscription (its own
	// listener and backfill query, not shared with LiveContext's); `derive:
	// false` keeps it fold-less, so it only merges rows.
	const { actions } = useRoomActions(room, visible, { derive: false });

	// Shared with Live Context: an empty harness id reads as unknown (#1030).
	const harnessKindOf = useMemo<HarnessKindOf>(
		() => makeHarnessKindOf(daemonOfRoom(room), harnesses),
		[harnesses, room],
	);

	const designLinkFor = useCallback(
		(t: ReviewThread): DesignLink | undefined => {
			const entry = t.element?.anchor.entry;
			if (!entry) return undefined;
			const pick = pickDesignHarness({ harnesses }, entry);
			return {
				available: pick != null,
				onShow: () => {
					if (pick) onShowInDesign(pick, entry, t.id);
				},
			};
		},
		[harnesses, onShowInDesign],
	);

	// #551: Design shows only while something is docked; derived, so the
	// stored tab survives an undock and comes back on the next dock.
	const hasDocked = design.docked.length > 0;
	const tab = effectiveRightPaneTab(storedTab, hasDocked);
	const shown = shownDesignHarness(design.docked, design.pick);

	return (
		<div className="sk-rp">
			<div className="sk-rp-tabs">
				{TABS.filter((t) => t.id !== "design" || hasDocked).map((t) => (
					<button
						type="button"
						key={t.id}
						className={`sk-rp-tab${tab === t.id ? " active" : ""}`}
						title={t.title}
						onClick={() => onTabChange(t.id)}
					>
						{t.label}
					</button>
				))}
			</div>

			<div className="sk-rp-body" style={{ display: tab === "context" ? "flex" : "none" }}>
				<LiveContext
					room={room}
					cwd={cwd}
					harnesses={harnesses}
					visible={visible && tab === "context"}
					gated={gated}
					showTurnCosts={showTurnCosts}
					onToggleTurnCosts={onToggleTurnCosts}
					onBranchChange={onBranchChange}
				/>
			</div>

			<div className="sk-rp-body" style={{ display: tab === "review" ? "flex" : "none" }}>
				{/* `visible` gates the work, not the mount: the review runs a
				    worktree watcher and a merge-base walk, and a room whose
				    review tab is not on screen should pay for neither. */}
				<ReviewPane
					room={room}
					cwd={cwd}
					actions={actions}
					harnessKindOf={harnessKindOf}
					activeHarness={activeHarness}
					visible={visible && tab === "review"}
					designLinkFor={designLinkFor}
				/>
			</div>

			{hasDocked && (
				<div className="sk-rp-body" style={{ display: tab === "design" ? "flex" : "none" }}>
					<RightPaneDesign
						room={design.room}
						docked={design.docked}
						shown={shown}
						visible={visible && tab === "design"}
						onPick={design.onPick}
						onEntryChange={design.onEntryChange}
						onDeviceChange={design.onDeviceChange}
						onUndock={design.onUndock}
					/>
				</div>
			)}
		</div>
	);
};

// #594: memo'd so a state change in another room skips this one.
export const RightPane = memo(RightPaneImpl);

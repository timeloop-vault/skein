// Live Context — right-pane card stack (issue #80).
//
// Replaces the old Status/Files tabbed pane. A vertical stack of
// resizable cards — Plan and Activity — that render what every agent in
// the room is doing, sourced from the `harness_actions` table via
// `useRoomActions`.
//
// It was three cards until #212: the Diff card became the review pane,
// the right pane grew tabs, and epic #52 got the one diff renderer it
// asked for instead of two that disagreed.
//
// Card-stack chrome (collapse, drag-resize, per-room layout persistence)
// plus the room subtitle. Both card bodies are their own modules:
//   - Activity (D2): rows + burst-collapse + auto-tail, virtualized (D2g)
//   - Plan (D4): per-harness plan reduced from plan_change rows
// The sub-agent inspector is deferred to a backend follow-up (#91).
//
// Spec: docs/live-context-handover.md. Visual reference:
// docs/design/skein/project/Live Context.html.

import { memo, useCallback, useEffect, useMemo, useState } from "react";
import { type HarnessKey, harnessKey, type RoomKey, splitRoomKey } from "../daemonKeys.ts";
import { type HarnessKindOf, resolveHarnessKind } from "../harnessAttribution.ts";
import { usePersistedState } from "../prefs.ts";
import type { Harness, HarnessKind } from "../types.ts";
import { ActivityCardBody, IDLE_AFTER_MS } from "./ActivityCard.tsx";
import { type CardLayout, CardStack, defaultLayout, normalizeLayout } from "./CardStack.tsx";
import { SessionTotals } from "./feedItems.tsx";
import "./chrome.css";
import { useReviewDiscovery } from "../review/useReviewData.ts";
import { PlanCardBody } from "./PlanCard.tsx";
import { planTotals } from "./plan.ts";
import { RoomSubtitle } from "./RoomSubtitle.tsx";
import { useRoomActions } from "./store.ts";
import { useGitBranchWatcher } from "./useGitBranchWatcher.ts";

interface LiveContextProps {
	room: RoomKey;
	cwd: string;
	/** The room's harnesses — used to resolve a row's `harnessId` to a
	 *  `HarnessKind` for its chip (the action store carries ids, chips
	 *  render by kind). */
	harnesses: Harness[];
	/** True iff this room is the active one (its `.sk-right` is
	 *  display:flex, not none). The Activity card needs it to re-pin its
	 *  auto-tail when shown — a hidden card can't measure scroll. */
	visible: boolean;
	/** The room shows a missing-folder / repo-mismatch card: review
	 *  discovery stays off so it can't baseline a foreign repo. */
	gated: boolean;
	/** Per-turn cost hair-lines in the Activity feed. User-level pref
	 *  owned by App (one LiveContext is mounted per room — instance-local
	 *  state would desync across rooms), toggled from the Activity card
	 *  head. Off by default (handover §12, resolved in the buildmap). */
	showTurnCosts: boolean;
	onToggleTurnCosts: () => void;
	/**
	 * Fired with this room's id + current HEAD branch on every git-watcher
	 * tick (or `null` for detached HEAD / non-git folders). The status bar
	 * reads this so a `git checkout` inside a harness reflects within the
	 * watcher's debounce window (issue #18) — previously owned by
	 * `LiveStatus`, now that the card stack is the right pane. Takes the
	 * roomId so App can pass one stable callback to every room (needed for
	 * the memo below to skip non-switching rooms).
	 */
	onBranchChange?: ((room: RoomKey, branch: string | null) => void) | undefined;
}

/// How many cards the stack holds: Plan, Activity. The Diff card moved
/// into the review pane in #212 (epic #52: one diff renderer, not two).
const CARD_COUNT = 2;

/// Idle-duration display: "14m" under an hour, "2h 14m" past it — the
/// §10 long-quiet artboard's format. Minute floor; never sub-minute
/// (the threshold guarantees at least 90 s).
function formatIdle(ms: number): string {
	const mins = Math.floor(ms / 60_000);
	if (mins < 60) return `${mins}m`;
	return `${Math.floor(mins / 60)}h ${mins % 60}m`;
}

// memo: a room switch re-renders App, which would otherwise re-render
// every mounted room's LiveContext (and reconcile its whole feed). With
// stable props from App (callbacks via useCallback, harnesses/roomId
// stable per room), only the rooms whose `visible` actually flips
// re-render — the rest bail out here.
export const LiveContext = memo(function LiveContext({
	room,
	cwd,
	harnesses,
	visible,
	gated,
	showTurnCosts,
	onToggleTurnCosts,
	onBranchChange,
}: LiveContextProps) {
	const { daemon } = splitRoomKey(room);
	const { actions, liveIds, derived, lastLiveArrivalMs } = useRoomActions(room, visible);
	// Two cards since #212 took the Diff card into the review pane.
	// Layouts persisted when there were three are reconciled rather than
	// discarded — losing a user's pane sizes over a refactor is a small
	// betrayal, and normalizeLayout costs nothing.
	const [stored, setLayout] = usePersistedState<CardLayout>(
		`liveContext:layout:${room}`,
		defaultLayout(CARD_COUNT),
	);
	const layout = useMemo(() => normalizeLayout(stored, CARD_COUNT), [stored]);

	// Resolve harnessId → kind for row chips: the row's stored kind, else
	// the current harness's, else null (unknown chip, #538).
	const harnessKindOf = useMemo<HarnessKindOf>(() => {
		const byKey = new Map<HarnessKey, HarnessKind>(harnesses.map((h) => [h.key, h.kind]));
		return (harnessId, storedKind) =>
			resolveHarnessKind(storedKind, harnessKey(daemon, harnessId), byKey);
	}, [harnesses, daemon]);

	// Plan-card group head wants the harness's instance name; fall back to
	// the id when a harness has been closed since its rows were logged.
	const harnessNameOf = useMemo(() => {
		const byKey = new Map<HarnessKey, string>(harnesses.map((h) => [h.key, h.name]));
		return (harnessId: string): string => byKey.get(harnessKey(daemon, harnessId)) ?? harnessId;
	}, [harnesses, daemon]);

	// Plan, head totals and event count come from the room's incremental
	// fold (roomFold.ts), not a rescan. Head totals are independent of the
	// per-turn hair-line toggle — the session's cost is a fact about the
	// room, not a display preference.
	const { planGroups, totals, eventCount } = derived;
	const planTally = useMemo(() => planTotals(planGroups), [planGroups]);

	// Keep the status-bar branch live (issue #18). Bind this room's id to
	// App's shared callback; the watcher holds it in a ref (deps [cwd]) so
	// this per-render closure never re-subscribes it. (The review pane runs
	// its own worktree watcher; this stays for the status-bar branch.)
	const onBranch = useCallback(
		(branch: string | null) => onBranchChange?.(room, branch),
		[onBranchChange, room],
	);
	useGitBranchWatcher(daemon, cwd, visible, onBranch);

	// Watcher-driven review discovery (#221): baselines a shell write, a
	// hand edit, or a files-harness save the moment it lands on disk, not
	// only what a harness `patch` row named. Runs for every active room
	// regardless of `visible` or which right-pane tab is open — a file
	// touched while looking at Live Context must still be pending when
	// the user switches to Review.
	useReviewDiscovery(room, cwd, gated);

	// "· idle 2h 14m" in the Activity head once the room's been silent
	// past the tail threshold (§10 long-quiet). A per-minute ticker
	// (visible rooms only) keeps the figure fresh; minute granularity is
	// all the format shows.
	const idleBasis = Math.max(derived.lastActionTs, lastLiveArrivalMs);
	const [now, setNow] = useState(() => Date.now());
	useEffect(() => {
		if (!visible) return;
		setNow(Date.now());
		const t = setInterval(() => setNow(Date.now()), 60_000);
		return () => clearInterval(t);
	}, [visible]);
	const idleFor =
		idleBasis > 0 && now - idleBasis > IDLE_AFTER_MS ? formatIdle(now - idleBasis) : undefined;

	const toggleCollapse = useCallback(
		(i: number) => {
			setLayout((prev) => {
				const fitted = normalizeLayout(prev, CARD_COUNT);
				const collapsed = [...fitted.collapsed];
				collapsed[i] = !collapsed[i];
				return { ...fitted, collapsed };
			});
		},
		[setLayout],
	);

	return (
		<div className="lc-pane">
			<RoomSubtitle
				awaySummary={derived.awaySummary}
				activityCount={derived.activityCount}
				lastActionTs={derived.lastActionTs}
			/>
			<CardStack
				layout={layout}
				onLayoutChange={setLayout}
				onToggleCollapse={toggleCollapse}
				cards={[
					{
						label: "Plan",
						meta: (
							<>
								<span>{planTally.now} now</span>
								<span className="plan-tally">
									· {planTally.done}/{planTally.total}
								</span>
							</>
						),
						body: (
							<PlanCardBody
								groups={planGroups}
								harnessKindOf={harnessKindOf}
								harnessNameOf={harnessNameOf}
							/>
						),
					},
					{
						label: "Activity",
						meta: (
							<>
								<span>{eventCount} events</span>
								<SessionTotals usd={totals.usd} tokens={totals.tokens} />
								{idleFor && <span className="idle-for">· idle {idleFor}</span>}
								{/* The whole card head is the collapse click target, so
								    the toggle must not let its click bubble. */}
								<button
									type="button"
									className={`lc-cost-toggle ${showTurnCosts ? "on" : ""}`}
									aria-pressed={showTurnCosts}
									title={showTurnCosts ? "hide per-turn cost lines" : "show per-turn cost lines"}
									onClick={(e) => {
										e.stopPropagation();
										onToggleTurnCosts();
									}}
								>
									$ costs
								</button>
							</>
						),
						body: (
							<ActivityCardBody
								actions={actions}
								liveIds={liveIds}
								harnessKindOf={harnessKindOf}
								// Collapsing the card display:nones its body exactly like
								// a room switch does, so it must gate the scroll/animation
								// effects the same way — otherwise rows arriving while
								// collapsed replay their slide-in en masse on expand, and
								// the auto-tail never re-pins.
								visible={visible && !layout.collapsed[1]}
								showTurnCosts={showTurnCosts}
								idleBasis={idleBasis}
							/>
						),
					},
				]}
			/>
		</div>
	);
});

import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { kindHasAgents } from "./agents.ts";
import { applyBranchTemplate, branchFieldProblem, taskSlug } from "./branchName.ts";
import { useAgentListing } from "./components.tsx";
import type { CreationOutcome } from "./creationOutcome.ts";
import type { DaemonId } from "./daemonKeys.ts";
import { localDaemonId } from "./localDaemon.ts";
import type { CreateRoomArgs } from "./NewRoomDialogTypes.ts";
import { folderStatusBlurb } from "./NewRoomStatusBlurb.tsx";
import { worktreeRootProblem } from "./newRoomHosts/hostChoice.ts";
import { useNewRoomHost } from "./newRoomHosts/useNewRoomHost.tsx";
import { useScopedMemory } from "./newRoomHosts/useScopedMemory.ts";
import { submitNewRoom } from "./newRoomSubmit.ts";
import type { PendingRequest } from "./pendingRooms/usePendingRooms.ts";
import {
	branchTemplateFor,
	type DefaultAgents,
	type FolderDefaults,
	type NewRoomMemory,
	type RecentFolder,
	startingAgent,
	startingHermesProfile,
} from "./prefs.ts";
import { pendingRoomDaemon } from "./roomCreateTarget.ts";
import type { HarnessKind } from "./types.ts";
import { useFolderInspect } from "./useFolderInspect.ts";
import { useNewRoomHermesProfile } from "./useNewRoomHermesProfile.ts";
import { useNewRoomTarget } from "./useNewRoomTarget.ts";
import { useRecentMenu } from "./useRecentMenu.ts";
import { useWorktreeProbe } from "./useWorktreeProbe.ts";
import { planRoom, worktreeGitFor, worktreeReadyProbe } from "./worktreeRoom.ts";

// Split out of `NewRoomDialog.tsx` (#19): the folder-inspection /
// branch-validation state, its effects, and the handlers that act on it.
// `NewRoomDialog` itself stays the JSX; this hook is everything that state
// machine needs to answer "what would submitting right now create".

export const useNewRoomForm = ({
	defaultCwd,
	initialCwd,
	initialDaemon,
	initialDefaults,
	defaultAgents,
	memory,
	appBranchTemplate,
	onRemember,
	onCommit,
	onStartPending,
	onClose,
}: {
	defaultCwd: string;
	/** Folder to open with — the active room's, or the last one used (#226). */
	initialCwd: string;
	/** The daemon the form starts on (#990); `null` = local id not known yet. */
	initialDaemon: DaemonId | null;
	/** Per-folder defaults for `initialCwd`, when we have seen it before. */
	initialDefaults: FolderDefaults | undefined;
	/** Settings' per-kind default agents (#248). A folder's own memory
	 *  still wins — see `startingAgent`. */
	defaultAgents: DefaultAgents;
	/** New Room memory (#227): looked up per-folder as `cwd` resolves, so
	 *  the proposed branch's template can follow the folder rather than
	 *  only the one it opened on. */
	memory: NewRoomMemory;
	/** Settings' app-wide branch template (#227). A folder's own
	 *  remembered template still wins — see `branchTemplateFor`. */
	appBranchTemplate: string;
	/** Called with the folder, its defaults and the target daemon after a room is created. */
	onRemember: (
		folder: string,
		defaults: Omit<FolderDefaults, "lastUsed">,
		daemon: DaemonId | null,
	) => void;
	/** Resolves once the room exists, or says why it does not. */
	onCommit: (args: CreateRoomArgs) => Promise<CreationOutcome>;
	/** Takes a room that needs a new worktree (#449). */
	onStartPending: (request: PendingRequest) => void;
	/** Closes the dialog. */
	onClose: () => void;
}) => {
	const [cwd, setCwd] = useState<string>(initialCwd);
	// #990: every probe and the worktree write go to this daemon.
	const { target, setTarget } = useNewRoomTarget(initialDaemon);
	const [task, setTask] = useState("");
	const [harness, setHarness] = useState<HarnessKind>(initialDefaults?.harness ?? "claude");
	// `undefined` = the tool's own default, which is a selectable row in
	// the field rather than the absence of a selection (#247).
	const [agent, setAgent] = useState<string | undefined>(() =>
		startingAgent(initialDefaults, initialDefaults?.harness ?? "claude", defaultAgents),
	);
	const { gateOnConsent, ...hermes } = useNewRoomHermesProfile(harness, initialDefaults);
	const [branchMode, setBranchMode] = useState<"worktree" | "current">(
		initialDefaults?.branchMode ?? "worktree",
	);
	// Validation of the picked folder on the target (#990).
	const {
		repoStatus,
		settledCwd,
		error,
		setError,
		setResolvedFromWorktree,
		resolvedFromWorktree,
		baseBranch,
		setBaseBranch,
	} = useFolderInspect(cwd, target, initialDefaults?.baseBranch ?? "");
	const [busy, setBusy] = useState(false);
	// Recent-folders dropdown (#233).
	const { showRecent, setShowRecent, recentRef } = useRecentMenu();
	// #990: every remembered lookup is the CURRENT target's.
	const { scoped, recent } = useScopedMemory(memory, target);

	const pickRecent = (r: RecentFolder) => {
		// Goes through the same state the text field and Browse… write, so
		// validation, worktree resolution and the `missing` check all run
		// exactly as they would for a hand-typed path.
		setCwd(r.folder);
		// Picking from the list is an explicit "take me to that folder", so
		// its remembered defaults come along — otherwise per-folder memory
		// would apply on open but not on switch, which is the whole point
		// of the dropdown. Typing or browsing deliberately does not do
		// this: silently changing the harness under someone mid-edit is a
		// surprise, and neither gesture names a folder we already know.
		setHarness(r.defaults.harness);
		setAgent(startingAgent(r.defaults, r.defaults.harness, defaultAgents));
		hermes.setHermesProfile(startingHermesProfile(r.defaults));
		setBranchMode(r.defaults.branchMode);
		// The validation effect drops this again if the branch is gone.
		setBaseBranch(r.defaults.baseBranch);
		// #227 review: re-attach the branch field so the picked folder's
		// own remembered template applies, rather than carrying over
		// whatever the previous folder's field held (typed or proposed).
		setBranchAttached(true);
		setShowRecent(false);
	};

	const slug = taskSlug(task);
	// The resolved folder, once validation has settled — falls back to
	// the raw `cwd` before the first settle so the template has *some*
	// folder to key on rather than always reading the app-wide default
	// on open.
	const branchTemplateFolder = settledCwd || cwd;
	const branchTemplate = branchTemplateFor(scoped, branchTemplateFolder, appBranchTemplate);
	const proposedBranch = applyBranchTemplate(branchTemplate, slug);

	// #227: the branch field follows `proposedBranch` until the user
	// types in it, then detaches — typing is a deliberate override.
	// Blurring an empty field re-attaches (`branchFieldAttachedAfterBlur`).
	const [branch, setBranch] = useState(proposedBranch);
	const [branchAttached, setBranchAttached] = useState(true);
	useEffect(() => {
		if (branchAttached) setBranch(proposedBranch);
	}, [proposedBranch, branchAttached]);

	// #247: the agents the chosen kind will accept in this folder.
	//
	// Keyed on the *settled* folder, not on `cwd`: the probe runs the
	// harness CLI, and `cwd` changes on every keystroke in the path
	// field. `settledCwd` only moves once the folder has resolved, which
	// the git validation below already debounces — so a typed path costs
	// one probe, not one per character.
	//
	// That folder is the picked one, which for a worktree room is the
	// repo root rather than the worktree that does not exist yet. The
	// worktree is branched off this repo, so it carries the same
	// `.claude/agents`; every other source (user dir, plugins) is
	// cwd-independent anyway.
	const agentListing = useAgentListing(
		kindHasAgents(harness) ? harness : null,
		settledCwd,
		undefined,
		target ?? undefined,
	);

	// A remembered agent the CLI no longer offers. Only ever set when
	// the list is authoritative — a degraded list cannot prove absence,
	// and saying "not found" on the strength of a CLI that would not run
	// is how a user ends up retyping a name that was fine.
	const agentMissing =
		agent !== undefined &&
		agentListing !== null &&
		agentListing.degraded === null &&
		!agentListing.agents.some((a) => a.name === agent);

	const isRepo = repoStatus.kind === "valid";
	// `missing` is deliberately excluded: a folder that isn't there is the
	// one unresolved state that must block submission (#226).
	const folderResolved = repoStatus.kind === "valid" || repoStatus.kind === "not-a-repo";

	// #227: the worktree folder a submit would create at the current
	// branch name, and whether one is already sitting there — debounced
	// and cancelled like the folder-validation effect above (#181: the
	// cancellation there was dead code until a prefilled field made a
	// stale response actually reachable; the same shape applies here).
	const { worktreePath, worktreeFolderExists, worktreeCheckPending } = useWorktreeProbe({
		isRepo,
		branchMode,
		branch,
		// Worktrees branch off the repo root, not a picked worktree.
		cwd: settledCwd || cwd,
		daemon: target,
	});

	// #990: a folder pick (Browse, a host switch) goes through the same state
	// as a picked recent folder, so the branch field follows the new folder.
	const applyFolder = (folder: string) => {
		setResolvedFromWorktree(false);
		setCwd(folder);
		setBranchAttached(true);
	};
	const host = useNewRoomHost({
		target,
		setTarget,
		cwd,
		initialCwd,
		defaultCwd,
		memory,
		applyFolder,
	});

	const fieldProblem =
		isRepo && branchMode === "worktree" && repoStatus.kind === "valid"
			? branchFieldProblem(
					branch,
					repoStatus.branches.map((b) => b.name),
					worktreeFolderExists,
				)
			: null;
	// A worktree beside a remote repo must still lie under that host's root.
	const branchProblem =
		fieldProblem ??
		(isRepo
			? worktreeRootProblem({
					remoteRoot: host.remoteRoot,
					remoteOs: host.remoteOs,
					branchMode,
					worktreePath,
				})
			: null);
	// The last two path segments, e.g. `skein-wt/fix-x` — the card is too
	// narrow for the full absolute path, which still shows in the field's
	// `title` on hover.
	const worktreeShortPath = worktreePath.split(/[/\\]/).filter(Boolean).slice(-2).join("/");

	// Submit is fine for both git-backed and plain folders. The branch /
	// worktree picker only gates submission when the folder *is* a repo.
	const canCreate =
		task.trim().length > 0 &&
		!busy &&
		// #990: the chosen host cannot take a room (not connected, no root, gone).
		host.problem === null &&
		folderResolved &&
		// #247: a name the CLI just told us it does not have would spawn
		// a harness that refuses to start (Claude) or quietly runs as
		// something else (opencode). Blocking here is cheap — the field
		// is right there — and it is the only place that choice can be
		// corrected without creating a room first.
		!agentMissing &&
		(!isRepo ||
			branchMode === "current" ||
			(baseBranch.length > 0 && branchProblem === null && !worktreeCheckPending));

	const browse = async () => {
		// A room on another host picks its folder in the app (#990, D14).
		if (host.isRemote) {
			host.openRemoteBrowse();
			return;
		}
		const start = cwd || defaultCwd;
		const picked = await openDialog({
			directory: true,
			multiple: false,
			title: "Pick a folder for this room",
			...(start ? { defaultPath: start } : {}),
		});
		if (typeof picked === "string") {
			// #227 review: same as `pickRecent` — a folder picked via the OS
			// dialog is as explicit a folder change as one from the recent
			// list, so the branch field goes back to following that
			// folder's own template.
			applyFolder(picked);
		}
	};

	const submit = () => {
		if (!canCreate || gateOnConsent()) return;
		void create();
	};

	const create = async () => {
		hermes.setConsent(null);
		const remember = (base: string, template?: string) =>
			onRemember(
				cwd,
				{
					baseBranch: base,
					harness,
					branchMode,
					...(agent ? { agent } : {}),
					...(harness === "hermes" ? { hermesProfile: hermes.hermesProfile } : {}),
					...(template ? { branchTemplate: template } : {}),
				},
				target,
			);
		await submitNewRoom({
			// A non-repo folder is always a plain-folder room (#231),
			// regardless of the (hidden, for a non-repo) branch-mode radio
			// — `planRoom` treats "worktree" on a non-repo folder as
			// an error, so this is the one place that distinction is made.
			prepare: () =>
				planRoom(
					{
						folder: cwd,
						task,
						harness,
						...(agent ? { agent } : {}),
						...(harness === "hermes" ? { hermesProfile: hermes.hermesProfile } : {}),
						branchMode: isRepo ? branchMode : "current",
						branch,
						baseBranch,
						branchTemplate,
					},
					worktreeGitFor(target),
				),
			// #449: the job outlives this dialog, so it holds only what was
			// true at submit; the pending hook supplies the create itself.
			startPending: (plan) => {
				const daemon = pendingRoomDaemon(target, localDaemonId());
				const git = worktreeGitFor(daemon);
				onStartPending({
					daemon,
					plan,
					addWorktree: () => git.addWorktree(plan.worktree),
					worktreeReady: worktreeReadyProbe(git, plan.worktree),
					remember: () => remember(plan.remember.baseBranch, plan.remember.branchTemplate),
				});
			},
			close: onClose,
			// The room is created on the daemon the form targeted (#990).
			commit: (args) => onCommit(target ? { ...args, daemon: target } : args),
			remember,
			setError,
			setBusy,
		});
	};

	const statusBlurb = folderStatusBlurb(repoStatus, resolvedFromWorktree);

	return {
		cwd,
		setCwd,
		target,
		host,
		task,
		setTask,
		harness,
		setHarness,
		agent,
		setAgent,
		...hermes,
		create,
		branchMode,
		setBranchMode,
		baseBranch,
		setBaseBranch,
		repoStatus,
		setResolvedFromWorktree,
		showRecent,
		setShowRecent,
		recentRef,
		recent,
		pickRecent,
		branch,
		setBranch,
		setBranchAttached,
		worktreePath,
		branchProblem,
		worktreeShortPath,
		agentListing,
		agentMissing,
		isRepo,
		canCreate,
		busy,
		error,
		statusBlurb,
		browse,
		submit,
	};
};

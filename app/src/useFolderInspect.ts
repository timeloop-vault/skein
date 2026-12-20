import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import type { DaemonId } from "./daemonKeys.ts";
import { isPathScopeRefusal, type SettledFolder, settledFolderFor } from "./folderInspectRules.ts";
import type { FolderInfoDto, RepoStatus } from "./NewRoomDialogTypes.ts";
import { pathScopeWording } from "./newRoomHosts/hostChoice.ts";

// Split out of `useNewRoomForm.tsx` (#990, size limit): validate the picked
// folder + load branches on the target daemon. Debounced so typing in the
// path field doesn't fire one round-trip per keystroke.

export const useFolderInspect = (
	cwd: string,
	target: DaemonId | null,
	initialBaseBranch: string,
) => {
	const [repoStatus, setRepoStatus] = useState<RepoStatus>({ kind: "empty" });
	// The folder the validation effect last resolved — a repo root or a
	// plain directory that exists. What #247's agent probe is keyed on.
	// Tied to the target it settled on (#990): after a host switch it reads
	// "" until the new target's inspect settles.
	const [settled, setSettled] = useState<SettledFolder>({ target, folder: "" });
	const settledCwd = settledFolderFor(settled, target);
	const [error, setError] = useState<string | null>(null);
	// Whether the picked folder is a linked worktree of the repo (#746).
	// `cwd` keeps the picked path; only the repo root is resolved.
	const [resolvedFromWorktree, setResolvedFromWorktree] = useState(false);
	const [baseBranch, setBaseBranch] = useState<string>(initialBaseBranch);

	// #181: `cancelled` lives in the effect body, not inside the timeout
	// callback, so the effect's own cleanup can actually set it.
	useEffect(() => {
		setError(null);
		if (!cwd) {
			setRepoStatus({ kind: "empty" });
			setSettled({ target, folder: "" });
			return undefined;
		}
		setRepoStatus({ kind: "checking" });
		let cancelled = false;
		const handle = window.setTimeout(() => {
			void (async () => {
				try {
					const info = await invoke<FolderInfoDto>("git_inspect_folder", {
						path: cwd,
						...(target ? { daemon: target } : {}),
					});
					if (cancelled) return;
					if (!info.exists) {
						setRepoStatus({ kind: "missing" });
						// A folder that is not there has no project agents and
						// cannot be a room.
						setSettled({ target, folder: "" });
						return;
					}
					if (!info.isRepo) {
						setRepoStatus({ kind: "not-a-repo" });
						setSettled({ target, folder: cwd });
						return;
					}
					// The picked folder stays the room's cwd (#746); a worktree
					// resolves to its repo only for the root (#226).
					setResolvedFromWorktree(info.resolvedFromWorktree);
					setRepoStatus({ kind: "valid", branches: info.branches, head: info.pickedHead });
					setSettled({ target, folder: info.root });
					// Default base branch to HEAD on first valid load. A
					// remembered branch survives only if the repo still has it.
					setBaseBranch((prev) => {
						const remembered = info.branches.some((b) => b.name === prev);
						if (prev && remembered) return prev;
						return info.head || info.branches[0]?.name || "";
					});
				} catch (err: unknown) {
					if (cancelled) return;
					const msg = err instanceof Error ? err.message : String(err);
					setError(pathScopeWording(`git: ${msg}`));
					// A scope refusal leaves the folder unresolved (#990).
					setRepoStatus({ kind: isPathScopeRefusal(msg) ? "refused" : "not-a-repo" });
					if (isPathScopeRefusal(msg)) setSettled({ target, folder: "" });
				}
			})();
		}, 200);
		return () => {
			cancelled = true;
			window.clearTimeout(handle);
		};
	}, [cwd, target]);

	return {
		repoStatus,
		settledCwd,
		error,
		setError,
		resolvedFromWorktree,
		setResolvedFromWorktree,
		baseBranch,
		setBaseBranch,
	};
};

import { type ReactElement, useEffect, useRef, useState } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import { HostFolderPicker } from "../hostFolder/HostFolderPicker.tsx";
import { isRemoteDaemon, localDaemonId } from "../localDaemon.ts";
import type { NewRoomMemory } from "../prefs.ts";
import { startingFolder, targetProblem } from "./hostChoice.ts";
import { showHostPicker } from "./hostOptions.ts";
import { memoryForDaemon } from "./scopedMemory.ts";
import { useHostOptions } from "./useHostOptions.ts";

// The New room form's host half (#990): the options, the usability of the
// chosen target, the folder a target starts with and the in-app browser for
// a remote one.

export const useNewRoomHost = ({
	target,
	setTarget,
	cwd,
	initialCwd,
	defaultCwd,
	memory,
	applyFolder,
}: {
	target: DaemonId | null;
	setTarget: (daemon: DaemonId) => void;
	cwd: string;
	initialCwd: string;
	defaultCwd: string;
	memory: NewRoomMemory;
	/** Sets the folder field the way a picked folder does. */
	applyFolder: (folder: string) => void;
}) => {
	const options = useHostOptions(localDaemonId());
	const selected = options.find((o) => o.daemon === target);
	const problem = targetProblem(options, target);
	const isRemote = target !== null && isRemoteDaemon(target);
	const remoteRoot = selected && !selected.isLocal ? selected.root : undefined;
	const [browseOpen, setBrowseOpen] = useState(false);
	// The folder rule has run for the opening target (or a pick replaced it).
	const startSettled = useRef(!isRemote);

	const folderFor = (daemon: DaemonId | null, option: typeof selected): string =>
		startingFolder({
			option,
			last: memoryForDaemon(memory, daemon, localDaemonId()).last,
			localDefault: defaultCwd,
		});

	const pickHost = (daemon: DaemonId) => {
		startSettled.current = true;
		setTarget(daemon);
		applyFolder(
			folderFor(
				daemon,
				options.find((o) => o.daemon === daemon),
			),
		);
	};

	// A remote target at open with no seeded folder: apply the rule once its
	// root is known.
	// biome-ignore lint/correctness/useExhaustiveDependencies: runs once per open, when the root arrives; the guard ref makes later renders no-ops.
	useEffect(() => {
		if (startSettled.current || remoteRoot === undefined) return;
		startSettled.current = true;
		// Keep a path typed or picked while the root was loading.
		if (initialCwd === "" && cwd === "") applyFolder(folderFor(target, selected));
	}, [remoteRoot]);

	const picker: ReactElement | null =
		isRemote && browseOpen && target !== null ? (
			<HostFolderPicker
				daemon={target}
				{...(selected ? { hostLabel: selected.label } : {})}
				{...(cwd ? { initialPath: cwd } : {})}
				onPick={(path) => {
					setBrowseOpen(false);
					applyFolder(path);
				}}
				onCancel={() => setBrowseOpen(false)}
			/>
		) : null;

	return {
		options,
		showField: showHostPicker(options) || problem !== null,
		problem,
		remoteRoot,
		remoteOs: selected?.os,
		isRemote,
		pickHost,
		openRemoteBrowse: () => setBrowseOpen(true),
		picker,
	};
};

// FilesBody — the body of a `files` harness (#49 phase B): tree on
// the left, buffer tabs + CodeMirror editor on the right, in the
// slot a terminal would occupy. Because harness bodies are mutually
// exclusive tabs, a visible Files body means no visible terminal —
// keystrokes structurally can't leak into a PTY.
//
// Buffer model (design handover §7/§8): multiple open files per
// Files harness; one EditorView per body with one EditorState per
// buffer (undo history and cursor survive tab switches); dirty ●
// replaces the close ×; reopening a file focuses its buffer; LRU
// eviction of clean buffers past MAX_BUFFERS. Mod+S saves via the
// room-scoped `write_file_text`; truncated large files open
// view-only (saving a truncated read would destroy the file's
// tail). Unsaved text exists only in memory — the dirty registry
// lets App prompt before any destroy path (harness/room close,
// quit).

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { daemonOfHarness, type HarnessKey } from "./daemonKeys.ts";
import { FileTree } from "./FileTree.tsx";
import { joinRootRel, leafOfRel, parentOfRel, registerFilesPane } from "./filesControl.ts";
import { ImageView } from "./ImageView.tsx";
import { MarkdownPreview } from "./mdPreview/MarkdownPreview.tsx";
import { MdModeSwitch } from "./mdPreview/MdModeSwitch.tsx";
import { isMarkdownPath, type MdViewMode, parseMdViewMode } from "./mdPreview/mdModes.ts";
import { usePersistedState } from "./prefs.ts";
import { Splitter } from "./Splitter.tsx";
import { useFileBuffers } from "./useFileBuffers.ts";
import "./FilesBody.css";

const DEFAULT_TREE_WIDTH = 280;

interface FilesBodyProps {
	harnessKey: HarnessKey;
	cwd: string;
	visible: boolean;
}

export const FilesBody = ({ harnessKey, cwd, visible }: FilesBodyProps) => {
	const daemon = daemonOfHarness(harnessKey);
	const [treeWidth, setTreeWidth] = usePersistedState<number>("filesTreeWidth", DEFAULT_TREE_WIDTH);
	const [mdModeRaw, setMdModeRaw] = usePersistedState<MdViewMode>("mdViewMode", "source");
	const {
		tabs,
		active,
		note,
		setNote,
		pendingClose,
		setPendingClose,
		hostRef,
		saveRef,
		imgRef,
		viewRef,
		docStore,
		selectTab,
		openFile,
		closeBuffer,
	} = useFileBuffers(harnessKey, visible);
	const [subPath, setSubPath] = useState("");

	// #873 (and #399 later): `openInRoomFiles` hands over a path relative to
	// the root. Navigate the tree to its folder and open/activate the tab —
	// openFile only adds or activates, so dirty buffers are never replaced.
	// Registering consumes an open parked while this body was unmounted.
	const openRel = useRef((_rel: string) => {});
	openRel.current = (rel) => {
		setSubPath(parentOfRel(rel));
		void openFile(joinRootRel(cwd, rel), leafOfRel(rel));
	};
	useEffect(
		() => registerFilesPane(harnessKey, { openPath: (rel) => openRel.current(rel) }),
		[harnessKey],
	);

	const activeTab = tabs.find((t) => t.path === active) ?? null;
	const isMd = !!active && !activeTab?.isImage && isMarkdownPath(active);
	const mdMode = parseMdViewMode(mdModeRaw);
	const previewOnly = isMd && mdMode === "preview";
	// CodeMirror was display:none or resized by the mode switch — re-measure.
	// biome-ignore lint/correctness/useExhaustiveDependencies: the mode and the tab are the triggers.
	useEffect(() => {
		viewRef.current?.requestMeasure();
	}, [mdMode, isMd, active, viewRef]);
	const pendingTab = pendingClose ? (tabs.find((t) => t.path === pendingClose) ?? null) : null;

	if (!cwd) {
		return <div className="sk-files-nocwd">this room has no folder to browse</div>;
	}

	return (
		<div className="sk-files-body">
			<Splitter
				direction="row"
				size={treeWidth}
				defaultSize={DEFAULT_TREE_WIDTH}
				onResize={setTreeWidth}
				minFirst={180}
				minSecond={320}
				first={
					<FileTree
						daemon={daemon}
						cwd={cwd}
						visible={visible}
						activePath={active}
						onOpenFile={(p, n) => void openFile(p, n)}
						subPath={subPath}
						setSubPath={setSubPath}
					/>
				}
				second={
					<div className="fp-editor-col">
						<div className="fp-buftabs">
							{tabs.map((t) => (
								<div
									key={t.path}
									className={`fp-buftab ${t.path === active ? "active" : ""}`}
									title={t.path}
									onClick={() => selectTab(t.path)}
								>
									<span className="name">{t.name}</span>
									{t.dirty ? (
										<span
											className="dot"
											title="unsaved changes — click to close"
											onClick={(e) => {
												e.stopPropagation();
												closeBuffer(t.path, false);
											}}
										>
											●
										</span>
									) : (
										<span
											className="x"
											onClick={(e) => {
												e.stopPropagation();
												closeBuffer(t.path, false);
											}}
										>
											×
										</span>
									)}
								</div>
							))}
						</div>
						{activeTab?.readOnly && !activeTab.isImage && (
							<div className="fp-notice">
								view only — file is over 256 KB or not valid UTF-8 (saving would mangle it)
							</div>
						)}
						{note && (
							<div
								className="fp-notice warn"
								title="click to dismiss"
								onClick={() => setNote(null)}
							>
								{note}
							</div>
						)}
						{isMd && <MdModeSwitch mode={mdMode} onChange={setMdModeRaw} />}
						<div className="fp-panes">
							<div
								ref={hostRef}
								className="fp-code"
								style={{
									display: active && !activeTab?.isImage && !previewOnly ? "block" : "none",
								}}
							/>
							{isMd && active && mdMode !== "source" && (
								<MarkdownPreview
									daemon={daemon}
									path={active}
									cwd={cwd}
									store={docStore}
									onOpenFile={(p, n) => void openFile(p, n)}
								/>
							)}
							{active && activeTab?.isImage && (
								<div className="fp-code">
									<ImageView
										path={active}
										loadKey={`${active}#${imgRef.current.get(active) ?? 0}`}
										load={() => invoke<ArrayBuffer>("read_image_bytes", { daemon, path: active })}
									/>
								</div>
							)}
						</div>
						{!active && (
							<div className="fp-empty">
								<div className="glyph">◇</div>
								<div className="title">No file open</div>
								<div className="hint">pick a file in the tree</div>
							</div>
						)}
						{pendingTab && (
							<div className="fp-confirm">
								<span>
									Save changes to <strong>{pendingTab.name}</strong>?
								</span>
								<button
									type="button"
									className="sk-btn primary"
									onClick={() => {
										void saveRef.current(pendingTab.path).then((ok) => {
											if (ok) closeBuffer(pendingTab.path, true);
											setPendingClose(null);
										});
									}}
								>
									Save
								</button>
								<button
									type="button"
									className="sk-btn"
									onClick={() => {
										closeBuffer(pendingTab.path, true);
										setPendingClose(null);
									}}
								>
									Discard
								</button>
								<button
									type="button"
									className="sk-btn ghost"
									onClick={() => setPendingClose(null)}
								>
									Cancel
								</button>
							</div>
						)}
					</div>
				}
			/>
		</div>
	);
};

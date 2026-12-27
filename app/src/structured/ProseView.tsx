// An agent message as Markdown, in the sans font. HTML reaches the DOM only
// through paintMarkdown (the sanctioned sink, docs/markdown-preview.md).
//
// Links: http, https and mailto open in the system browser; everything else
// (file links, anchors, blocked schemes) is inert. Local images and Mermaid
// are not hydrated: this view has no file opener and no image cache.

import { openUrl } from "@tauri-apps/plugin-opener";
import { useContext, useLayoutEffect, useRef } from "react";
import { decideLinkAction } from "../mdPreview/mdActions.ts";
import { markLinksFocusable, paintMarkdown } from "../mdPreview/mdSafe.ts";
import "../mdPreview/MarkdownPreview.css";
import { TranscriptContext } from "./TranscriptContext.ts";

const linkOf = (e: Event): HTMLElement | null =>
	e.target instanceof Element ? e.target.closest<HTMLElement>("a[data-md-link]") : null;

export const ProseView = ({ text }: { text: string }) => {
	const { cwd } = useContext(TranscriptContext);
	const rootRef = useRef<HTMLDivElement | null>(null);
	// A virtual file under the room's folder, so a relative link resolves
	// against the room (and a file link stays inert).
	const virtualPath = `${cwd.replace(/[\\/]+$/, "")}/message.md`;

	// A layout effect, so the text has its height before the transcript scrolls to
	// the bottom (a child's layout effects run before its parent's, #1151).
	useLayoutEffect(() => {
		const root = rootRef.current;
		if (!root) return;
		try {
			paintMarkdown(root, text, { fileAbsPath: virtualPath, roomCwd: cwd });
			markLinksFocusable(root);
		} catch (err: unknown) {
			root.textContent = text;
			console.warn("structured: markdown render failed", err);
		}
	}, [text, cwd, virtualPath]);

	const act = (a: HTMLElement) => {
		const action = decideLinkAction(a.dataset, virtualPath);
		if (action.type === "open-url") void openUrl(action.url).catch(() => {});
	};

	return (
		<div
			ref={rootRef}
			className="sv-prose md-preview"
			onClick={(e) => {
				const a = linkOf(e.nativeEvent);
				if (!a) return;
				e.preventDefault();
				act(a);
			}}
			onKeyDown={(e) => {
				if (e.key !== "Enter") return;
				const a = linkOf(e.nativeEvent);
				if (!a) return;
				e.preventDefault();
				act(a);
			}}
		/>
	);
};

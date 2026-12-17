// MarkdownPreview — the rendered view of the active Markdown buffer (#861).
// Follows the UNSAVED text through a DocStore (version bump, text pulled on
// demand), debounced while typing and immediate on tab switch. Mounted only
// when the view mode shows a preview.

import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import type { DaemonId } from "../daemonKeys.ts";
import type { DocStore } from "./docStore.ts";
import { decideLinkAction, type MdClickAction, samePath } from "./mdActions.ts";
import { hydrateImages, ImageUrlCache } from "./mdImages.ts";
import { enhanceMermaid } from "./mdMermaid.ts";
import { markLinksFocusable, paintMarkdown } from "./mdSafe.ts";
import { findAnchorIndex, slugify } from "./mdTargets.ts";
import "./MarkdownPreview.css";

const TYPING_DEBOUNCE_MS = 150;

interface MarkdownPreviewProps {
	/** The daemon the room's files live on (#986); it reads the images. */
	daemon: DaemonId;
	/** Absolute path of the active Markdown buffer. */
	path: string;
	/** The room's folder, which scopes links and images. */
	cwd: string;
	store: DocStore;
	onOpenFile: (path: string, name: string) => void;
}

const PENDING_TTL_MS = 10_000;

function scrollToAnchor(root: HTMLElement, slug: string): void {
	const els = [...root.querySelectorAll<HTMLElement>("[data-md-anchor]")];
	const i = findAnchorIndex(
		els.map((h) => h.dataset["mdAnchor"] ?? ""),
		slug,
		slugify,
	);
	els[i]?.scrollIntoView({ block: "start" });
}

const leaf = (p: string): string => p.split(/[/\\]/).pop() ?? p;

export const MarkdownPreview = ({ daemon, path, cwd, store, onOpenFile }: MarkdownPreviewProps) => {
	const rootRef = useRef<HTMLDivElement | null>(null);
	const version = useSyncExternalStore(store.subscribe, store.getVersion);
	const cacheRef = useRef<{ path: string; cache: ImageUrlCache } | null>(null);
	const renderedPathRef = useRef<string | null>(null);
	const latest = useRef({ path, onOpenFile });
	latest.current = { path, onOpenFile };
	// A cross-file `other.md#slug`: scrolled to after that path's first paint.
	const pendingRef = useRef<{ path: string; from: string; slug: string; at: number } | null>(null);
	const [dark, setDark] = useState(false);

	// Follow the app theme: a flip repaints so Mermaid diagrams re-render.
	useEffect(() => {
		const app = rootRef.current?.closest(".sk-app");
		if (!app) return;
		const read = () => setDark(app.classList.contains("sk-dark"));
		read();
		const mo = new MutationObserver(read);
		mo.observe(app, { attributes: true, attributeFilter: ["class"] });
		return () => mo.disconnect();
	}, []);

	useEffect(
		() => () => {
			cacheRef.current?.cache.dispose();
			cacheRef.current = null;
		},
		[],
	);

	// biome-ignore lint/correctness/useExhaustiveDependencies: `version` is the trigger; the text is pulled from the store.
	useEffect(() => {
		const root = rootRef.current;
		if (!root) return;
		const ctrl = new AbortController();
		const run = () => {
			let entry = cacheRef.current;
			if (!entry || entry.path !== path) {
				entry?.cache.dispose();
				entry = { path, cache: new ImageUrlCache(daemon) };
				cacheRef.current = entry;
			}
			renderedPathRef.current = path;
			try {
				paintMarkdown(root, store.getText(), { fileAbsPath: path, roomCwd: cwd });
			} catch (err: unknown) {
				root.textContent = `preview failed: ${err instanceof Error ? err.message : String(err)}`;
				return;
			}
			markLinksFocusable(root);
			hydrateImages(root, entry.cache, ctrl.signal);
			void enhanceMermaid(root, { dark, signal: ctrl.signal }).catch(() => {});
			const pending = pendingRef.current;
			if (pending) {
				if (samePath(pending.path, path)) {
					pendingRef.current = null;
					if (Date.now() - pending.at < PENDING_TTL_MS) scrollToAnchor(root, pending.slug);
				} else if (!samePath(pending.from, path)) pendingRef.current = null;
			}
		};
		// Immediate on first paint / tab switch; debounced while typing.
		const immediate = renderedPathRef.current !== path;
		const timer = immediate ? null : setTimeout(run, TYPING_DEBOUNCE_MS);
		if (immediate) run();
		return () => {
			if (timer !== null) clearTimeout(timer);
			ctrl.abort();
		};
	}, [version, path, cwd, store, dark]);

	// One delegated handler. Links carry no href, so nothing navigates.
	useEffect(() => {
		const root = rootRef.current;
		if (!root) return;
		const execute = (a: HTMLElement) => {
			const action: MdClickAction = decideLinkAction(a.dataset, latest.current.path);
			switch (action.type) {
				case "open-url":
					void openUrl(action.url).catch(() => {});
					break;
				case "scroll":
					scrollToAnchor(root, action.slug);
					break;
				case "open-file":
					// If the open fails the path never paints; the entry then
					// expires or is dropped by the next unrelated path.
					pendingRef.current = action.slug
						? {
								path: action.path,
								from: latest.current.path,
								slug: action.slug,
								at: Date.now(),
							}
						: null;
					latest.current.onOpenFile(action.path, leaf(action.path));
					break;
				case "none":
					break;
			}
		};
		const linkOf = (e: Event): HTMLElement | null =>
			e.target instanceof Element ? e.target.closest<HTMLElement>("a[data-md-link]") : null;
		const onClick = (e: MouseEvent) => {
			const a = linkOf(e);
			if (!a) return;
			e.preventDefault();
			execute(a);
		};
		const onAux = (e: MouseEvent) => {
			const a = linkOf(e);
			if (!a) return;
			e.preventDefault();
			if (e.button === 1) execute(a);
		};
		const onKey = (e: KeyboardEvent) => {
			if (e.key !== "Enter") return;
			const a = linkOf(e);
			if (!a) return;
			e.preventDefault();
			execute(a);
		};
		// A local .svg is shown from a same-origin blob: URL; the webview's image
		// context menu ("open image in new window") would load it as a document
		// at the app origin, where its scripts would run with IPC.
		const onContext = (e: Event) => {
			if (e.target instanceof HTMLImageElement) e.preventDefault();
		};
		root.addEventListener("contextmenu", onContext);
		root.addEventListener("click", onClick);
		root.addEventListener("auxclick", onAux);
		root.addEventListener("keydown", onKey);
		return () => {
			root.removeEventListener("contextmenu", onContext);
			root.removeEventListener("click", onClick);
			root.removeEventListener("auxclick", onAux);
			root.removeEventListener("keydown", onKey);
		};
	}, []);

	return <div ref={rootRef} className="md-preview" />;
};

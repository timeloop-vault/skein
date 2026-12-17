// Local images in the Markdown preview (#861), loaded the way #409 loads an
// image tab: bytes from `read_image_bytes` (room scope + size cap enforced in
// Rust), a Blob, an object URL we mint ourselves. No `src` ever comes from
// the document, and nothing is fetched from the network.

import { invoke } from "@tauri-apps/api/core";
import type { DaemonId } from "../daemonKeys.ts";
import { describeImageError, imageMime, isImagePath } from "../imageFiles.ts";

/** Blob URLs per absolute path, for the life of one open file. */
export class ImageUrlCache {
	private readonly entries = new Map<string, Promise<string>>();
	private readonly urls = new Set<string>();
	private disposed = false;

	/** `daemon` is the host of the room's files (#986). */
	constructor(private readonly daemon: DaemonId) {}

	get(path: string): Promise<string> {
		let p = this.entries.get(path);
		if (!p) {
			p = invoke<ArrayBuffer>("read_image_bytes", { daemon: this.daemon, path }).then((buf) => {
				const url = URL.createObjectURL(
					new Blob([buf], { type: imageMime(path) ?? "application/octet-stream" }),
				);
				if (this.disposed) URL.revokeObjectURL(url);
				else this.urls.add(url);
				return url;
			});
			this.entries.set(path, p);
			// A failed load is retried next render, not cached.
			p.catch(() => this.entries.delete(path));
		}
		return p;
	}

	/** Forget `path` and revoke its blob URL, so the next `get` re-reads the file. */
	evict(path: string): void {
		const p = this.entries.get(path);
		if (!p) return;
		this.entries.delete(path);
		p.then(
			(url) => {
				URL.revokeObjectURL(url);
				this.urls.delete(url);
			},
			() => {},
		);
	}

	/** Revoke every URL; the cache is unusable afterwards. */
	dispose(): void {
		this.disposed = true;
		for (const u of this.urls) URL.revokeObjectURL(u);
		this.urls.clear();
		this.entries.clear();
	}
}

const leaf = (p: string): string => p.split(/[/\\]/).pop() ?? p;

function showFailure(img: HTMLImageElement, reason: string): void {
	const span = document.createElement("span");
	span.className = "md-img-failed";
	span.textContent = `${img.alt || leaf(img.dataset["mdPath"] ?? "image")} — ${reason}`;
	img.replaceWith(span);
}

/** Give each local image placeholder a blob URL we created. */
export function hydrateImages(root: HTMLElement, cache: ImageUrlCache, signal: AbortSignal): void {
	for (const img of root.querySelectorAll<HTMLImageElement>('img[data-md-img="local"]')) {
		const path = img.dataset["mdPath"];
		if (!path || !isImagePath(path)) {
			showFailure(img, "not a supported image");
			continue;
		}
		img.draggable = false;
		// Corrupt bytes load as a blob fine and then fail to decode.
		img.addEventListener("error", () => {
			cache.evict(path); // the next paint re-reads the file
			if (!signal.aborted && img.isConnected) showFailure(img, "could not be decoded");
		});
		cache.get(path).then(
			(url) => {
				if (!signal.aborted && img.isConnected) img.src = url;
			},
			(err: unknown) => {
				if (signal.aborted || !img.isConnected) return;
				const msg = err instanceof Error ? err.message : String(err);
				showFailure(img, describeImageError(msg));
			},
		);
	}
}

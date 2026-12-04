// View-mode model for the Markdown preview (#861). Pure.

export type MdViewMode = "source" | "preview" | "split";

export const MD_VIEW_MODES: readonly MdViewMode[] = ["source", "split", "preview"];

const MD_EXT_RE = /\.(md|markdown|mdx)$/i;

/** Whether a file path names a Markdown document (by extension only). */
export const isMarkdownPath = (path: string): boolean => MD_EXT_RE.test(path);

/** Validate a persisted value; anything unknown falls back to "source". */
export const parseMdViewMode = (raw: unknown): MdViewMode =>
	raw === "preview" || raw === "split" || raw === "source" ? raw : "source";

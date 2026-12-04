// What a click on a rendered Markdown link does (#861). Pure: the component
// reads the clicked element's dataset and executes the returned action.

export type MdClickAction =
	| { type: "open-url"; url: string }
	| { type: "scroll"; slug: string }
	| { type: "open-file"; path: string; slug?: string }
	| { type: "none" };

export type LinkDataset = Readonly<Record<string, string | undefined>>;

const NONE: MdClickAction = { type: "none" };
const OPENABLE_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/** Re-check at click time, independent of the renderer's classification. */
const isOpenableUrl = (url: string): boolean => {
	try {
		return OPENABLE_PROTOCOLS.has(new URL(url).protocol);
	} catch {
		return false;
	}
};

const normPath = (p: string): string => {
	const fwd = p.replace(/\\/g, "/");
	return /^([A-Za-z]:|\/\/)/.test(fwd) ? fwd.toLowerCase() : fwd;
};

export const samePath = (a: string, b: string): boolean => normPath(a) === normPath(b);

export function decideLinkAction(ds: LinkDataset, currentPath: string): MdClickAction {
	switch (ds["mdLink"]) {
		case "external": {
			const url = ds["mdUrl"] ?? "";
			return isOpenableUrl(url) ? { type: "open-url", url } : NONE;
		}
		case "anchor": {
			const slug = ds["mdSlug"];
			return slug ? { type: "scroll", slug } : NONE;
		}
		case "file": {
			const path = ds["mdPath"];
			if (!path) return NONE;
			const slug = ds["mdSlug"];
			if (samePath(path, currentPath)) return slug ? { type: "scroll", slug } : NONE;
			return slug ? { type: "open-file", path, slug } : { type: "open-file", path };
		}
		default:
			return NONE;
	}
}

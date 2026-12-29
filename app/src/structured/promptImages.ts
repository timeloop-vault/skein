// Images pasted into the structured view's prompt box (#1170): the limits,
// what a paste means, the scaled size, the refusals and the label. Pure; the
// browser half is prepareImage.ts.

export const IMAGE_TYPES: readonly string[] = [
	"image/png",
	"image/jpeg",
	"image/gif",
	"image/webp",
];
export const MAX_IMAGES = 5;
/** Characters of base64 per image, after scaling. */
export const MAX_IMAGE_BASE64 = 5_000_000;
/** A longer side than this is scaled down to it. */
export const MAX_IMAGE_SIDE = 2576;

export const TYPE_REFUSAL = "Only PNG, JPEG, GIF and WebP images can be pasted";
export const COUNT_REFUSAL = `At most ${MAX_IMAGES} images per message`;
export const SIZE_REFUSAL = "That image is over 5 MB, even after scaling";
export const UNREADABLE_REFUSAL = "That image could not be read";
export const LOCKED_REFUSAL = "Images can't be added while a message is waiting to send";

export interface PromptImage {
	id: string;
	mimeType: string;
	/** Base64, without the `data:` prefix. */
	data: string;
	width: number;
	height: number;
	/** Decoded byte count. */
	size: number;
}

export type PasteChoice =
	/** Leave the paste to the textarea. */
	| { kind: "text" }
	/** `take`: indices into the types given. `refusal`: why others were left out. */
	| { kind: "images"; take: number[]; refusal?: string }
	| { kind: "refused"; reason: string };

/** What a paste means. `fileTypes` are the clipboard's file items' types,
 *  `held` the number of images already on the message. A paste that carries
 *  text is a text paste: Word and Excel add a picture of it. */
export function choosePaste(
	hasText: boolean,
	fileTypes: readonly string[],
	held: number,
): PasteChoice {
	const images = fileTypes.flatMap((type, i) => (type.startsWith("image/") ? [{ type, i }] : []));
	if (hasText || images.length === 0) return { kind: "text" };
	const accepted = images.filter((f) => IMAGE_TYPES.includes(f.type)).map((f) => f.i);
	if (accepted.length === 0) return { kind: "refused", reason: TYPE_REFUSAL };
	const take = accepted.slice(0, Math.max(MAX_IMAGES - held, 0));
	if (take.length === 0) return { kind: "refused", reason: COUNT_REFUSAL };
	const refusal =
		take.length < accepted.length
			? COUNT_REFUSAL
			: accepted.length < images.length
				? TYPE_REFUSAL
				: undefined;
	return refusal === undefined ? { kind: "images", take } : { kind: "images", take, refusal };
}

export function typeRefusal(mimeType: string): string | null {
	return IMAGE_TYPES.includes(mimeType) ? null : TYPE_REFUSAL;
}

/** For adding one more image to `held`. */
export function countRefusal(held: number): string | null {
	return held < MAX_IMAGES ? null : COUNT_REFUSAL;
}

export function sizeRefusal(base64Chars: number): string | null {
	return base64Chars <= MAX_IMAGE_BASE64 ? null : SIZE_REFUSAL;
}

/** The base64 characters `bytes` bytes encode to. */
export const base64Length = (bytes: number): number => 4 * Math.ceil(bytes / 3);

export function scaledSize(width: number, height: number): { width: number; height: number } {
	const long = Math.max(width, height);
	if (long <= MAX_IMAGE_SIDE) return { width, height };
	const scale = (side: number) => Math.max(1, Math.round((side * MAX_IMAGE_SIDE) / long));
	return { width: scale(width), height: scale(height) };
}

/** Whether an image must be drawn again; otherwise its bytes go unchanged. */
export function needsEncode(width: number, height: number, bytes: number): boolean {
	return Math.max(width, height) > MAX_IMAGE_SIDE || base64Length(bytes) > MAX_IMAGE_BASE64;
}

/** The types to encode as, in order, until one fits: the source's (a canvas
 *  cannot write GIF, so PNG), then JPEG. */
export function encodeTypes(sourceType: string): string[] {
	const first = sourceType === "image/gif" ? "image/png" : sourceType;
	return first === "image/jpeg" ? [first] : [first, "image/jpeg"];
}

function sizeText(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
	return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** "Image · PNG · 420 KB"; the size is left out when it is not known. */
export function imageLabel(mimeType: string, size?: number): string {
	const format = mimeType.slice(mimeType.indexOf("/") + 1);
	const known = IMAGE_TYPES.includes(mimeType);
	const name = known ? (format === "webp" ? "WebP" : format.toUpperCase()) : format;
	return ["Image", name, size === undefined ? "" : sizeText(size)].filter(Boolean).join(" · ");
}

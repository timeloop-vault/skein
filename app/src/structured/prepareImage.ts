// A pasted File to a PromptImage (#1170). Browser calls only: the decisions
// are promptImages.ts's.

import {
	base64Length,
	encodeTypes,
	needsEncode,
	type PromptImage,
	SIZE_REFUSAL,
	scaledSize,
	sizeRefusal,
	typeRefusal,
	UNREADABLE_REFUSAL,
} from "./promptImages.ts";

export type PreparedImage = { ok: true; image: PromptImage } | { ok: false; reason: string };

const QUALITY = 0.92;

function toBase64(blob: Blob): Promise<string> {
	return new Promise((resolve, reject) => {
		const reader = new FileReader();
		reader.onload = () => {
			const url = String(reader.result);
			resolve(url.slice(url.indexOf(",") + 1));
		};
		reader.onerror = () => reject(reader.error);
		reader.readAsDataURL(blob);
	});
}

function draw(
	source: ImageBitmap,
	width: number,
	height: number,
	type: string,
): Promise<Blob | null> {
	const canvas = document.createElement("canvas");
	canvas.width = width;
	canvas.height = height;
	const ctx = canvas.getContext("2d");
	if (!ctx) return Promise.resolve(null);
	if (type === "image/jpeg") {
		// JPEG has no alpha: transparent parts would turn black.
		ctx.fillStyle = "white";
		ctx.fillRect(0, 0, width, height);
	}
	ctx.drawImage(source, 0, 0, width, height);
	return new Promise((resolve) => canvas.toBlob(resolve, type, QUALITY));
}

async function done(blob: Blob, width: number, height: number): Promise<PreparedImage> {
	const data = await toBase64(blob);
	const image = {
		id: crypto.randomUUID(),
		// A canvas that cannot write the asked type says what it wrote instead.
		mimeType: blob.type,
		data,
		width,
		height,
		size: blob.size,
	};
	return { ok: true, image };
}

export async function prepareImage(file: File): Promise<PreparedImage> {
	const refused = typeRefusal(file.type);
	if (refused !== null) return { ok: false, reason: refused };
	let bitmap: ImageBitmap | undefined;
	try {
		bitmap = await createImageBitmap(file);
		if (!needsEncode(bitmap.width, bitmap.height, file.size)) {
			return await done(file, bitmap.width, bitmap.height);
		}
		const { width, height } = scaledSize(bitmap.width, bitmap.height);
		for (const type of encodeTypes(file.type)) {
			const blob = await draw(bitmap, width, height, type);
			if (blob && sizeRefusal(base64Length(blob.size)) === null) {
				return await done(blob, width, height);
			}
		}
		return { ok: false, reason: SIZE_REFUSAL };
	} catch {
		return { ok: false, reason: UNREADABLE_REFUSAL };
	} finally {
		bitmap?.close();
	}
}

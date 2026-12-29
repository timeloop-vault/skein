import { describe, expect, it } from "vitest";
import {
	base64Length,
	COUNT_REFUSAL,
	choosePaste,
	countRefusal,
	encodeTypes,
	imageLabel,
	needsEncode,
	SIZE_REFUSAL,
	scaledSize,
	sizeRefusal,
	TYPE_REFUSAL,
	typeRefusal,
} from "./promptImages.ts";

describe("choosePaste", () => {
	it("is a text paste when there is text, even with an image beside it", () => {
		expect(choosePaste(true, ["image/png"], 0)).toEqual({ kind: "text" });
		expect(choosePaste(true, ["image/tiff"], 0)).toEqual({ kind: "text" });
	});

	it("is left alone without an image", () => {
		expect(choosePaste(false, [], 0)).toEqual({ kind: "text" });
		expect(choosePaste(false, ["application/pdf"], 0)).toEqual({ kind: "text" });
	});

	it("takes the accepted types", () => {
		const types = ["image/png", "image/jpeg", "image/gif", "image/webp"];
		expect(choosePaste(false, types, 0)).toEqual({ kind: "images", take: [0, 1, 2, 3] });
	});

	it("refuses other types, and says so when only some are taken", () => {
		expect(choosePaste(false, ["image/tiff"], 0)).toEqual({
			kind: "refused",
			reason: TYPE_REFUSAL,
		});
		expect(choosePaste(false, ["image/bmp", "image/png"], 0)).toEqual({
			kind: "images",
			take: [1],
			refusal: TYPE_REFUSAL,
		});
	});

	it("stops at five", () => {
		expect(choosePaste(false, ["image/png", "image/png"], 4)).toEqual({
			kind: "images",
			take: [0],
			refusal: COUNT_REFUSAL,
		});
		expect(choosePaste(false, ["image/png"], 5)).toEqual({
			kind: "refused",
			reason: COUNT_REFUSAL,
		});
	});
});

describe("image limits", () => {
	it("checks type, count and size", () => {
		expect(typeRefusal("image/webp")).toBeNull();
		expect(typeRefusal("image/svg+xml")).toBe("Only PNG, JPEG, GIF and WebP images can be pasted");
		expect(countRefusal(4)).toBeNull();
		expect(countRefusal(5)).toBe("At most 5 images per message");
		expect(sizeRefusal(5_000_000)).toBeNull();
		expect(sizeRefusal(5_000_001)).toBe(SIZE_REFUSAL);
		expect([base64Length(0), base64Length(1), base64Length(3), base64Length(4)]).toEqual([
			0, 4, 4, 8,
		]);
	});

	it("scales a long side to 2576, keeping the aspect ratio", () => {
		expect(scaledSize(2576, 100)).toEqual({ width: 2576, height: 100 });
		expect(scaledSize(5152, 2000)).toEqual({ width: 2576, height: 1000 });
		expect(scaledSize(1000, 5152)).toEqual({ width: 500, height: 2576 });
		expect(scaledSize(100_000, 1)).toEqual({ width: 2576, height: 1 });
	});

	it("redraws only an image over a limit", () => {
		expect(needsEncode(2576, 2576, 3_750_000)).toBe(false);
		expect(needsEncode(2577, 10, 100)).toBe(true);
		expect(needsEncode(10, 10, 3_750_001)).toBe(true);
	});

	it("encodes as the source type, then JPEG; a GIF becomes PNG", () => {
		expect(encodeTypes("image/png")).toEqual(["image/png", "image/jpeg"]);
		expect(encodeTypes("image/webp")).toEqual(["image/webp", "image/jpeg"]);
		expect(encodeTypes("image/gif")).toEqual(["image/png", "image/jpeg"]);
		expect(encodeTypes("image/jpeg")).toEqual(["image/jpeg"]);
	});
});

describe("imageLabel", () => {
	it("names the format and the size", () => {
		expect(imageLabel("image/png", 430_080)).toBe("Image · PNG · 420 KB");
		expect(imageLabel("image/jpeg", 2_621_440)).toBe("Image · JPEG · 2.5 MB");
		expect(imageLabel("image/webp", 12)).toBe("Image · WebP · 12 B");
	});

	it("does without a size or a known type", () => {
		expect(imageLabel("image/gif")).toBe("Image · GIF");
		expect(imageLabel("image/svg+xml")).toBe("Image · svg+xml");
		expect(imageLabel("")).toBe("Image");
	});
});

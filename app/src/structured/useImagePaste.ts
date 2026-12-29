// The prompt box's paste handler (#1170): what was pasted goes to
// `choosePaste`, and each taken file through `prepareImage` into the draft.

import { type ClipboardEvent, useCallback, useEffect, useRef } from "react";
import { preparingCount } from "./heldPrompt.ts";
import { prepareImage } from "./prepareImage.ts";
import { choosePaste, LOCKED_REFUSAL } from "./promptImages.ts";
import type { PromptHold } from "./usePromptHold.ts";

/** The pasted files. Read in the event: the clipboard is empty after it. */
function pastedFiles(data: DataTransfer): File[] {
	const files = Array.from(data.files);
	if (files.length > 0) return files;
	return Array.from(data.items).flatMap((item) => {
		const file = item.kind === "file" ? item.getAsFile() : null;
		return file ? [file] : [];
	});
}

export function useImagePaste(hold: PromptHold): (e: ClipboardEvent) => void {
	const { current, prepareStarted, prepareEnded, addImage, showNotice } = hold;
	const mounted = useRef(true);
	// Pastes are added in the order they were made, however long each takes.
	const queue = useRef<Promise<void>>(Promise.resolve());

	useEffect(() => {
		mounted.current = true;
		return () => {
			mounted.current = false;
		};
	}, []);

	return useCallback(
		(e: ClipboardEvent) => {
			const hasText = e.clipboardData.getData("text/plain") !== "";
			const files = pastedFiles(e.clipboardData);
			const held = current();
			const choice = choosePaste(
				hasText,
				files.map((f) => f.type),
				held.images.length + preparingCount(held),
			);
			if (choice.kind === "text") return;
			e.preventDefault();
			if (held.kind !== "draft") return showNotice(LOCKED_REFUSAL);
			if (choice.kind === "refused") return showNotice(choice.reason);
			if (choice.refusal !== undefined) showNotice(choice.refusal);
			const preparing = choice.take.flatMap((i) => {
				const file = files[i];
				if (!file) return [];
				prepareStarted();
				return [prepareImage(file)];
			});
			queue.current = queue.current.then(async () => {
				for (const result of preparing) {
					const prepared = await result;
					if (!mounted.current) return;
					// In one tick with `addImage`, so no submit falls between them.
					prepareEnded();
					if (prepared.ok) addImage(prepared.image);
					else showNotice(prepared.reason);
				}
			});
		},
		[current, prepareStarted, prepareEnded, addImage, showNotice],
	);
}

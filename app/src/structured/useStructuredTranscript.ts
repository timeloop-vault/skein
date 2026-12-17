// Subscribes to a structured harness's update stream and folds it into a
// transcript (#938). Items are queued and applied once per animation frame:
// streaming chunks arrive far faster than a frame, and each fold copies lists.

import { useEffect, useState } from "react";
import type { HarnessKey } from "../daemonKeys.ts";
import { subscribeStructured } from "./api.ts";
import { applyItem, initialTranscript, type TranscriptState } from "./transcript.ts";
import type { StructuredStreamItem } from "./types.ts";

export interface TranscriptView {
	state: TranscriptState;
	/** Set when the attach failed (the daemon refused or is unreachable). */
	error: string | null;
}

export function useStructuredTranscript(harness: HarnessKey): TranscriptView {
	const [view, setView] = useState<TranscriptView>(() => ({
		state: initialTranscript(),
		error: null,
	}));

	useEffect(() => {
		let cancelled = false;
		let unsubscribe: (() => Promise<void>) | undefined;
		let frame = 0;
		let state = initialTranscript();
		const queue: StructuredStreamItem[] = [];
		setView({ state, error: null });

		const flush = () => {
			frame = 0;
			if (cancelled) return;
			const now = Date.now();
			for (const item of queue.splice(0)) state = applyItem(state, item, now);
			setView((v) => ({ ...v, state }));
		};
		const onItem = (item: StructuredStreamItem) => {
			queue.push(item);
			if (frame === 0) frame = requestAnimationFrame(flush);
		};

		subscribeStructured(harness, onItem)
			.then((unsub) => {
				if (cancelled) void unsub().catch(() => {});
				else unsubscribe = unsub;
			})
			.catch((err: unknown) => {
				if (cancelled) return;
				setView((v) => ({ ...v, error: err instanceof Error ? err.message : String(err) }));
			});

		return () => {
			cancelled = true;
			if (frame !== 0) cancelAnimationFrame(frame);
			if (unsubscribe) void unsubscribe().catch(() => {});
		};
	}, [harness]);

	return view;
}

// Copy to the clipboard, with a short "Copied" confirmation.

import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { useEffect, useRef, useState } from "react";

export function useCopy(): { copied: boolean; copy: (text: string) => void } {
	const [copied, setCopied] = useState(false);
	const timer = useRef<number | undefined>(undefined);

	useEffect(() => () => window.clearTimeout(timer.current), []);

	const copy = (text: string): void => {
		void writeText(text)
			.then(() => {
				setCopied(true);
				window.clearTimeout(timer.current);
				timer.current = window.setTimeout(() => setCopied(false), 1500);
			})
			.catch(() => {});
	};

	return { copied, copy };
}
